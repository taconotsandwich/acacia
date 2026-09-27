use std::sync::Arc;

use glam::Vec3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::AudioSourceDomain;
use super::oscillator::StartSource;
use super::{AudioSourceKey, AudioState, TrackedVoice};
use crate::command::{AudioCommand, SpatialParams, VoiceStart};
use crate::voice::fade::Fade;
use crate::voice::scoring::VirtualVoice;
use crate::voice::source::{VoiceSource, VoiceState};
use crate::{AudioClip, AudioClipData, AudioError, Placement, PlayOptions, VoiceId};

const MAX_SOURCE_CHANNELS: u16 = 8;
const MAX_RATE_RATIO: f32 = 4.0;
const MIN_PITCH: f32 = 1.0 / 16.0;
const MAX_PITCH: f32 = 4.0;

impl AudioState {
    pub fn play(&mut self, clip: &AudioClip, options: &PlayOptions) -> Result<VoiceId, AudioError> {
        self.play_source(StartSource::Clip(clip), options)
    }

    pub(super) fn play_source(
        &mut self,
        source: StartSource<'_>,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        self.reconcile_voices();
        let output_sample_rate = self.clock.sample_rate();
        source
            .validate(output_sample_rate, options)
            .inspect_err(|_| self.diagnostics.reject_voice())?;
        let (sample_rate, total_frames) = source.format(output_sample_rate);
        validate_options(options)?;
        if options.marker_positions.len() > 4096
            || options
                .marker_positions
                .iter()
                .any(|position| !position.is_finite() || *position < 0.0)
        {
            return Err(AudioError::InvalidParameter {
                name: "marker positions",
                reason: "at most 4096 finite, non-negative positions are supported",
            });
        }
        let cue_markers = source
            .clip()
            .filter(|_| options.use_clip_markers && options.marker_positions.is_empty())
            .map(|clip| clip.metadata.cues.as_slice());
        if cue_markers.is_some_and(|cues| {
            cues.len() > 4096 || cues.iter().any(|cue| cue.frame > total_frames)
        }) {
            return Err(AudioError::InvalidParameter {
                name: "clip cues",
                reason: "at most 4096 cues within the clip are supported",
            });
        }
        let (position, tracked_source) = placement_details(options.placement);
        if position.is_some_and(|position| !position.is_finite()) {
            return Err(AudioError::InvalidParameter {
                name: "position",
                reason: "must be finite",
            });
        }
        let attenuation = position.map(|_| options.attenuation.clone().unwrap_or_default());
        let spatial = position
            .zip(attenuation.as_ref())
            .map(|(position, attenuation)| SpatialParams {
                position,
                velocity: Vec3::ZERO,
                min_distance: attenuation.min_distance,
                max_distance: attenuation.max_distance,
                attenuation_model: attenuation.model.clone(),
                cone: options.cone,
                occlusion: options.occlusion,
            });
        let voice_position = position.unwrap_or(Vec3::ZERO);
        let (min_distance, max_distance, attenuation_model) = attenuation
            .map(|attenuation| {
                (
                    attenuation.min_distance,
                    attenuation.max_distance,
                    attenuation.model,
                )
            })
            .unwrap_or((
                1.0,
                100.0,
                crate::spatial::attenuation::AttenuationModel::Linear,
            ));
        let pitch = options.pitch.clamp(MIN_PITCH, MAX_PITCH);
        let mut start_frame =
            (f64::from(options.start_seconds) * f64::from(sample_rate)).min(u64::MAX as f64) as u64;
        let loop_region = options
            .loop_region
            .clone()
            .or_else(|| options.looping.then_some(0..total_frames));
        if let Some(region) = &loop_region {
            if region.start >= region.end
                || region.end > total_frames
                || region.end > u64::MAX / u64::from(source.clip().map_or(1, |clip| clip.channels))
            {
                return Err(AudioError::InvalidParameter {
                    name: "loop region",
                    reason: "must be a non-empty source-frame range within the clip",
                });
            }
            if start_frame >= region.end {
                start_frame =
                    region.start + (start_frame - region.start) % (region.end - region.start);
            }
        }
        let voice = VirtualVoice {
            id: VoiceId(0),
            position: voice_position,
            velocity: Vec3::ZERO,
            volume: options.volume,
            pitch,
            pan: options.pan,
            priority: options.priority,
            min_distance,
            max_distance,
            attenuation_model,
            state: VoiceState::Playing,
            bus: options.bus,
            playback_position: start_frame,
        };
        let spatializer = self
            .spatializers
            .prepare(options.spatializer.as_deref(), output_sample_rate)?;
        let preset = self.prepare_voice_preset(
            options
                .preset
                .as_ref()
                .unwrap_or(&crate::VoicePreset::default()),
        )?;
        let Some(allocation) = self.voice_pool.allocate_reversible(voice) else {
            self.diagnostics.reject_voice();
            return Err(AudioError::NoVoiceSlot);
        };
        let voice_id = allocation.id;
        let start_seconds = start_frame as f64 / f64::from(sample_rate);
        let offset = if source
            .clip()
            .is_some_and(|clip| matches!(clip.data, AudioClipData::Streaming { .. }))
            && loop_region.is_none()
        {
            start_seconds
        } else {
            0.0
        };
        let monitor = match cue_markers {
            Some(cues) => crate::VoiceMonitor::from_cues(cues, sample_rate, start_seconds, offset),
            None => crate::VoiceMonitor::new(
                &options.marker_positions,
                sample_rate,
                start_seconds,
                offset,
            ),
        };
        let tracked = TrackedVoice {
            volume_modulators: preset.volume_modulators,
            oscillator: source.oscillator(),
            fade_points: Default::default(),
            pcm: std::array::from_fn(|_| None),
            sends: preset.sends,
            effects: preset.controls,
            monitor: monitor.clone(),
            clip: source.clip().cloned(),
            looping: loop_region.is_some(),
            loop_region: loop_region.clone(),
        };
        let start = VoiceStart {
            volume_modulators: preset.volume_modulators,
            effects: preset.chain,
            sends: preset.sends,
            spatializer,
            monitor: Some(monitor),
            bus: options.bus,
            priority: options.priority,
            start_at: options.start_at,
            start_frame,
            looping: loop_region.is_some(),
            loop_region,
            fade_in: options.fade_in,
            volume: options.volume,
            pitch,
            pan: options.pan,
            spatial,
        };
        let command = match self.play_command(source, voice_id, start) {
            Ok(command) => command,
            Err(error) => {
                self.voice_pool.rollback(allocation);
                return Err(error);
            }
        };
        if self.try_send(command).is_err() {
            self.voice_pool.rollback(allocation);
            return Err(AudioError::CommandQueueFull);
        }
        self.tracked_voices.insert(voice_id, tracked);
        if let Some(preset) = &options.preset {
            self.queue_preset_impulses(voice_id, preset);
        }
        if let Some(source) = tracked_source {
            self.tracked_audio_sources
                .entry(source)
                .or_default()
                .push(voice_id);
        }
        Ok(voice_id)
    }

    fn play_command(
        &mut self,
        source: StartSource<'_>,
        voice_id: VoiceId,
        mut start: VoiceStart,
    ) -> Result<AudioCommand, AudioError> {
        let StartSource::Clip(clip) = source else {
            return Ok(AudioCommand::PlayOscillator {
                voice_id,
                oscillator: source.oscillator().expect("oscillator source"),
                start,
            });
        };
        match &clip.data {
            AudioClipData::Buffer(data) => Ok(AudioCommand::PlayVoice {
                voice_id,
                source: VoiceSource::Buffer,
                clip_data: Arc::clone(data),
                clip_sample_rate: clip.sample_rate,
                clip_channels: clip.channels,
                start,
            }),
            AudioClipData::Streaming {
                path,
                codec,
                encoded,
            } => {
                use crate::stream::source::StreamSource;
                use crate::stream::worker::{StreamDriver, StreamOpen};
                if self.streams.is_none() {
                    let capacity = self.runtime_config.max_stream_voices as usize;
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(control) = &self.runtime_control {
                        self.streams = Some(control.stream_driver(
                            capacity,
                            self.diagnostics.clone(),
                            self.reclaim_rx.clone(),
                        )?);
                    }
                    if self.streams.is_none() {
                        self.streams = Some(Arc::new(StreamDriver::new(
                            capacity,
                            self.diagnostics.clone(),
                            self.reclaim_rx.clone(),
                        )?));
                    }
                }
                let source = match encoded {
                    Some(bytes) => StreamSource::Bytes(Arc::clone(bytes)),
                    None => StreamSource::Path(path.clone()),
                };
                let (stream, release) = self
                    .streams
                    .as_ref()
                    .expect("stream driver initialized")
                    .open(StreamOpen {
                    source,
                    codec: *codec,
                    source_rate: clip.sample_rate,
                    output_rate: self.clock.sample_rate(),
                    channels: clip.channels,
                    latency_ms: self.runtime_config.stream_ring_ms,
                    decode_frames: self.runtime_config.stream_decode_frames,
                    start_frame: start.start_frame,
                    looping: start.looping,
                    loop_region: start.loop_region.clone(),
                    total_frames: clip.frames,
                })?;
                if start.loop_region.is_none() {
                    start.start_frame = 0;
                    start.looping = false;
                }
                Ok(AudioCommand::PlayStream {
                    voice_id,
                    stream,
                    release,
                    start,
                })
            }
        }
    }

    pub fn key_off(&self, voice_id: VoiceId) -> Result<(), AudioError> {
        self.send_control(AudioCommand::KeyOffVoice { voice_id })
    }

    pub fn stop(&mut self, voice_id: VoiceId, fade: Fade) -> Result<(), AudioError> {
        self.send_control(AudioCommand::StopVoice { voice_id, fade })?;
        if let Some(voice) = self.find_voice_mut(voice_id) {
            voice.state = if fade.seconds > 0.0 {
                VoiceState::Stopping
            } else {
                VoiceState::Inactive
            };
        }
        Ok(())
    }

    /// Stop the voice once the output clock reaches `dsp_sample`, fading out
    /// from there. With `PlayOptions::start_at` this bounds a voice to a
    /// sample-accurate window; a stop at or before the start cancels it.
    pub fn stop_at(
        &self,
        voice_id: VoiceId,
        dsp_sample: u64,
        fade: Fade,
    ) -> Result<(), AudioError> {
        self.send_control(AudioCommand::StopVoiceAt {
            voice_id,
            dsp_sample,
            fade,
        })
    }

    pub fn pause(&mut self, voice_id: VoiceId) -> Result<(), AudioError> {
        self.send_control(AudioCommand::PauseVoice { voice_id })?;
        if let Some(voice) = self.find_voice_mut(voice_id) {
            voice.state = VoiceState::Paused;
        }
        Ok(())
    }

    pub fn resume(&mut self, voice_id: VoiceId) -> Result<(), AudioError> {
        self.send_control(AudioCommand::ResumeVoice { voice_id })?;
        if let Some(voice) = self.find_voice_mut(voice_id)
            && voice.state == VoiceState::Paused
        {
            voice.state = VoiceState::Playing;
        }
        Ok(())
    }

    pub fn set_volume(
        &mut self,
        voice_id: VoiceId,
        volume: f32,
        fade: Fade,
    ) -> Result<(), AudioError> {
        validate_non_negative(volume, "volume")?;
        self.send_control(AudioCommand::SetVoiceVolume {
            voice_id,
            volume,
            fade,
        })?;
        if let Some(voice) = self.find_voice_mut(voice_id) {
            voice.volume = volume;
        }
        Ok(())
    }

    pub fn set_pitch(&mut self, voice_id: VoiceId, pitch: f32) -> Result<(), AudioError> {
        validate_positive(pitch, "pitch")?;
        let pitch = pitch.clamp(MIN_PITCH, MAX_PITCH);
        self.send_control(AudioCommand::SetVoicePitch { voice_id, pitch })?;
        if let Some(voice) = self.find_voice_mut(voice_id) {
            voice.pitch = pitch;
        }
        Ok(())
    }

    pub fn set_pan(&mut self, voice_id: VoiceId, pan: f32) -> Result<(), AudioError> {
        if !pan.is_finite() || !(-1.0..=1.0).contains(&pan) {
            return Err(AudioError::InvalidParameter {
                name: "pan",
                reason: "must be finite and in the range -1..=1",
            });
        }
        self.send_control(AudioCommand::SetVoicePan { voice_id, pan })?;
        if let Some(voice) = self.find_voice_mut(voice_id) {
            voice.pan = pan;
        }
        Ok(())
    }

    pub fn voice_state(&self, voice_id: VoiceId) -> VoiceState {
        if self
            .tracked_voices
            .get(&voice_id)
            .is_some_and(|tracked| tracked.monitor.read().state.is_terminal())
        {
            return VoiceState::Inactive;
        }
        self.find_voice(voice_id)
            .map_or(VoiceState::Inactive, |voice| voice.state)
    }

    pub fn set_placement(
        &mut self,
        voice_id: VoiceId,
        placement: Placement,
    ) -> Result<(), AudioError> {
        let (position, source) = placement_details(Some(placement));
        self.find_voice(voice_id).ok_or(AudioError::NoVoiceSlot)?;
        let position = position.unwrap_or(Vec3::ZERO);
        if !position.is_finite() {
            return Err(AudioError::InvalidParameter {
                name: "position",
                reason: "must be finite",
            });
        }
        self.send_control(AudioCommand::SetVoicePosition { voice_id, position })?;
        self.tracked_audio_sources.retain(|_, voices| {
            voices.retain(|id| *id != voice_id);
            !voices.is_empty()
        });
        if let Some(source) = source {
            self.tracked_audio_sources
                .entry(source)
                .or_default()
                .push(voice_id);
        }
        if let Some(voice) = self.find_voice_mut(voice_id) {
            voice.position = position;
        }
        Ok(())
    }

    #[cfg(feature = "ffi")]
    pub(crate) fn has_voice(&self, voice_id: VoiceId) -> bool {
        self.voice_state(voice_id) != VoiceState::Inactive
    }

    pub fn voice_volume(&self, voice_id: VoiceId) -> Option<f32> {
        self.find_voice(voice_id).map(|voice| voice.volume)
    }

    pub fn voice_pitch(&self, voice_id: VoiceId) -> Option<f32> {
        self.find_voice(voice_id).map(|voice| voice.pitch)
    }

    pub fn voice_pan(&self, voice_id: VoiceId) -> Option<f32> {
        self.find_voice(voice_id).map(|voice| voice.pan)
    }

    pub fn master_volume(&self) -> f32 {
        self.master_volume
    }

    pub fn set_master_volume(&mut self, volume: f32) -> Result<(), AudioError> {
        if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
            return Err(AudioError::InvalidParameter {
                name: "master volume",
                reason: "must be finite and in the range 0..=1",
            });
        }
        self.send_control(AudioCommand::SetMasterVolume { volume })?;
        self.master_volume = volume;
        Ok(())
    }

    pub fn paused(&self) -> bool {
        self.clock.manually_paused()
    }

    pub fn set_paused(&mut self, paused: bool) -> Result<(), AudioError> {
        self.send_control(AudioCommand::SetDspClockPause { paused })?;
        self.clock.set_paused(paused);
        Ok(())
    }

    pub fn speed_of_sound(&self) -> f32 {
        self.speed_of_sound
    }

    pub fn set_speed_of_sound(&mut self, speed: f32) -> Result<(), AudioError> {
        validate_positive(speed, "speed of sound")?;
        self.send_control(AudioCommand::SetSpeedOfSound { speed })?;
        self.speed_of_sound = speed;
        Ok(())
    }

    pub(super) fn send_control(&self, command: AudioCommand) -> Result<(), AudioError> {
        self.try_send(command)
            .map_err(|_| AudioError::CommandQueueFull)
    }

    fn find_voice(&self, voice_id: VoiceId) -> Option<&VirtualVoice> {
        self.voice_pool
            .virtual_voices
            .iter()
            .find(|voice| voice.id == voice_id)
    }

    pub(super) fn find_voice_mut(&mut self, voice_id: VoiceId) -> Option<&mut VirtualVoice> {
        self.voice_pool
            .virtual_voices
            .iter_mut()
            .find(|voice| voice.id == voice_id)
    }
}

pub(super) fn validate_clip(clip: &AudioClip, output_sample_rate: u32) -> Result<(), AudioError> {
    if !clip.load_type_matches_data() {
        return Err(AudioError::InvalidClipMetadata);
    }
    validate_render_format(clip.sample_rate, clip.channels, output_sample_rate)?;
    if let AudioClipData::Buffer(data) = &clip.data {
        let channels = usize::from(clip.channels);
        if data.len() % channels != 0 {
            return Err(AudioError::InvalidClipMetadata);
        }
    }
    Ok(())
}

pub(super) fn validate_render_format(
    sample_rate: u32,
    channels: u16,
    output_sample_rate: u32,
) -> Result<(), AudioError> {
    if channels == 0 || sample_rate == 0 {
        return Err(AudioError::InvalidClipMetadata);
    }
    if channels > MAX_SOURCE_CHANNELS {
        return Err(AudioError::TooManyChannels {
            channels,
            max_channels: MAX_SOURCE_CHANNELS,
        });
    }
    let ratio = f64::from(sample_rate) / f64::from(output_sample_rate.max(1));
    if ratio > f64::from(MAX_RATE_RATIO) {
        return Err(AudioError::SampleRateRatioExceeded {
            ratio,
            max_ratio: MAX_RATE_RATIO,
        });
    }
    Ok(())
}

fn validate_options(options: &PlayOptions) -> Result<(), AudioError> {
    options
        .cone
        .map_or(Ok(()), crate::DirectionalCone::validate)?;
    options.occlusion.validate()?;
    validate_non_negative(options.volume, "volume")?;
    validate_positive(options.pitch, "pitch")?;
    if !options.pan.is_finite() || !(-1.0..=1.0).contains(&options.pan) {
        return Err(AudioError::InvalidParameter {
            name: "pan",
            reason: "must be finite and in the range -1..=1",
        });
    }
    if !options.start_seconds.is_finite() || options.start_seconds < 0.0 {
        return Err(AudioError::InvalidParameter {
            name: "start_seconds",
            reason: "must be non-negative and finite",
        });
    }
    Ok(())
}

pub(super) fn validate_non_negative(value: f32, name: &'static str) -> Result<(), AudioError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(AudioError::InvalidParameter {
            name,
            reason: "must be non-negative and finite",
        })
    }
}

fn validate_positive(value: f32, name: &'static str) -> Result<(), AudioError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(AudioError::InvalidParameter {
            name,
            reason: "must be positive and finite",
        })
    }
}

fn placement_details(placement: Option<Placement>) -> (Option<Vec3>, Option<AudioSourceKey>) {
    let Some(placement) = placement else {
        return (None, None);
    };
    match placement {
        #[cfg(feature = "dimension-3d")]
        Placement::At3D(position) => (Some(position), None),
        #[cfg(feature = "dimension-3d")]
        Placement::Attached3D(entity) => (
            Some(Vec3::ZERO),
            Some(AudioSourceKey {
                entity,
                domain: AudioSourceDomain::Source3D,
            }),
        ),
        #[cfg(feature = "dimension-2d")]
        Placement::At2D(position) => (Some(Vec3::new(position.x, position.y, 0.0)), None),
        #[cfg(feature = "dimension-2d")]
        Placement::Attached2D(entity) => (
            Some(Vec3::ZERO),
            Some(AudioSourceKey {
                entity,
                domain: AudioSourceDomain::Source2D,
            }),
        ),
    }
}

#[cfg(test)]
#[path = "../tests/state_play.rs"]
mod tests;
