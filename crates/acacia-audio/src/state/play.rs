use std::sync::Arc;

#[cfg(any(feature = "wav", feature = "vorbis"))]
use std::borrow::Cow;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
use glam::Vec3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::AudioSourceDomain;
use super::{AudioSourceKey, AudioState};
use crate::command::{AudioCommand, SpatialParams, VoiceStart};
use crate::spatial::attenuation::Attenuation;
use crate::voice::fade::Fade;
use crate::voice::scoring::VirtualVoice;
use crate::voice::source::{VoiceSource, VoiceState};
#[cfg(any(feature = "wav", feature = "vorbis"))]
use crate::AudioDecoder;
use crate::{AudioClip, AudioClipData, AudioCodec, AudioError, BusId, VoiceId};

const MAX_SOURCE_CHANNELS: u16 = 8;
const MAX_RATE_RATIO: f32 = 4.0;
const MIN_PITCH: f32 = 1.0 / 16.0;
const MAX_PITCH: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement {
    #[cfg(feature = "dimension-3d")]
    At3D(Vec3),
    #[cfg(feature = "dimension-3d")]
    Attached3D(Entity),
    #[cfg(feature = "dimension-2d")]
    At2D(Vec2),
    #[cfg(feature = "dimension-2d")]
    Attached2D(Entity),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayOptions {
    pub bus: BusId,
    pub volume: f32,
    pub pitch: f32,
    pub pan: f32,
    pub start_seconds: f32,
    pub looping: bool,
    pub priority: u8,
    pub fade_in: Fade,
    pub attenuation: Option<Attenuation>,
    pub placement: Option<Placement>,
    pub start_at: Option<u64>,
}

impl Default for PlayOptions {
    fn default() -> Self {
        Self {
            bus: BusId(0),
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            start_seconds: 0.0,
            looping: false,
            priority: 128,
            fade_in: Fade::NONE,
            attenuation: None,
            placement: None,
            start_at: None,
        }
    }
}

impl AudioState {
    pub fn play(&mut self, clip: &AudioClip, options: &PlayOptions) -> Result<VoiceId, AudioError> {
        let output_sample_rate = self.clock.sample_rate();
        validate_clip(clip, output_sample_rate).inspect_err(|_| self.diagnostics.reject_voice())?;
        validate_options(options)?;
        let resolved = resolve_clip_data(clip, output_sample_rate).inspect_err(|error| {
            if matches!(
                error,
                AudioError::InvalidClipMetadata
                    | AudioError::TooManyChannels { .. }
                    | AudioError::SampleRateRatioExceeded { .. }
            ) {
                self.diagnostics.reject_voice();
            }
        })?;
        validate_render_format(resolved.sample_rate, resolved.channels, output_sample_rate)
            .inspect_err(|_| self.diagnostics.reject_voice())?;
        let (position, tracked_source) = placement_details(options.placement);
        let attenuation = position.map(|_| options.attenuation.clone().unwrap_or_default());
        let spatial = position
            .zip(attenuation.as_ref())
            .map(|(position, attenuation)| SpatialParams {
                position,
                velocity: Vec3::ZERO,
                min_distance: attenuation.min_distance,
                max_distance: attenuation.max_distance,
                attenuation_model: attenuation.model.clone(),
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
        let start_frame = (f64::from(options.start_seconds) * f64::from(resolved.sample_rate))
            .min(u64::MAX as f64) as u64;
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
        let Some(allocation) = self.voice_pool.allocate_reversible(voice) else {
            self.diagnostics.reject_voice();
            return Err(AudioError::NoVoiceSlot);
        };
        let voice_id = allocation.id;
        let command = AudioCommand::PlayVoice {
            voice_id,
            source: resolved.source,
            clip_data: resolved.data,
            clip_sample_rate: resolved.sample_rate,
            clip_channels: resolved.channels,
            start: VoiceStart {
                bus: options.bus,
                priority: options.priority,
                start_at: options.start_at,
                start_frame,
                looping: options.looping,
                fade_in: options.fade_in,
                volume: options.volume,
                pitch,
                pan: options.pan,
                spatial,
            },
        };
        if self.try_send(command).is_err() {
            self.voice_pool.rollback(allocation);
            return Err(AudioError::CommandQueueFull);
        }
        if let Some(source) = tracked_source {
            self.tracked_audio_sources
                .entry(source)
                .or_default()
                .push(voice_id);
        }
        Ok(voice_id)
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

    pub fn pause(&mut self, voice_id: VoiceId) -> Result<(), AudioError> {
        self.send_control(AudioCommand::PauseVoice { voice_id })?;
        if let Some(voice) = self.find_voice_mut(voice_id) {
            voice.state = VoiceState::Paused;
        }
        Ok(())
    }

    pub fn resume(&mut self, voice_id: VoiceId) -> Result<(), AudioError> {
        self.send_control(AudioCommand::ResumeVoice { voice_id })?;
        if let Some(voice) = self.find_voice_mut(voice_id) {
            if voice.state == VoiceState::Paused {
                voice.state = VoiceState::Playing;
            }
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
        self.find_voice(voice_id)
            .map_or(VoiceState::Inactive, |voice| voice.state)
    }

    pub(crate) fn has_voice(&self, voice_id: VoiceId) -> bool {
        self.find_voice(voice_id).is_some()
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
        self.clock.is_paused()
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

    fn send_control(&self, command: AudioCommand) -> Result<(), AudioError> {
        self.try_send(command)
            .map_err(|_| AudioError::CommandQueueFull)
    }

    fn find_voice(&self, voice_id: VoiceId) -> Option<&VirtualVoice> {
        self.voice_pool
            .virtual_voices
            .iter()
            .find(|voice| voice.id == voice_id)
    }

    fn find_voice_mut(&mut self, voice_id: VoiceId) -> Option<&mut VirtualVoice> {
        self.voice_pool
            .virtual_voices
            .iter_mut()
            .find(|voice| voice.id == voice_id)
    }
}

struct ResolvedClipData {
    data: Arc<[f32]>,
    sample_rate: u32,
    channels: u16,
    source: VoiceSource,
}

fn validate_clip(clip: &AudioClip, output_sample_rate: u32) -> Result<(), AudioError> {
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

fn validate_render_format(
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

fn validate_non_negative(value: f32, name: &'static str) -> Result<(), AudioError> {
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

fn resolve_clip_data(
    clip: &AudioClip,
    output_sample_rate: u32,
) -> Result<ResolvedClipData, AudioError> {
    match &clip.data {
        AudioClipData::Buffer(data) => Ok(ResolvedClipData {
            data: Arc::clone(data),
            sample_rate: clip.sample_rate,
            channels: clip.channels,
            source: VoiceSource::Buffer,
        }),
        AudioClipData::Streaming {
            path,
            codec,
            encoded,
        } => decode_streaming_clip(path, *codec, encoded.as_deref(), output_sample_rate),
    }
}

fn decode_streaming_clip(
    path: &std::path::Path,
    codec: AudioCodec,
    encoded: Option<&[u8]>,
    output_sample_rate: u32,
) -> Result<ResolvedClipData, AudioError> {
    #[cfg(not(any(feature = "wav", feature = "vorbis")))]
    let _ = (encoded, output_sample_rate);

    match codec {
        #[cfg(feature = "wav")]
        AudioCodec::Wav => {
            let bytes = streaming_clip_bytes(path, encoded)?;
            decode_all(
                crate::stream::wav::WavDecoder::new(&bytes)?,
                output_sample_rate,
            )
        }
        #[cfg(not(feature = "wav"))]
        AudioCodec::Wav => Err(AudioError::UnsupportedFormat(format!(
            "WAV streaming clip '{}' requires the `wav` feature",
            path.display()
        ))),
        #[cfg(feature = "vorbis")]
        AudioCodec::Vorbis => {
            let bytes = streaming_clip_bytes(path, encoded)?;
            decode_all(
                crate::stream::vorbis::VorbisDecoder::new(&bytes)?,
                output_sample_rate,
            )
        }
        #[cfg(not(feature = "vorbis"))]
        AudioCodec::Vorbis => Err(AudioError::UnsupportedFormat(format!(
            "Vorbis streaming clip '{}' requires the `vorbis` feature",
            path.display()
        ))),
        AudioCodec::Opus | AudioCodec::Flac | AudioCodec::Qoa => Err(
            AudioError::UnsupportedFormat("this codec requires the stream worker".into()),
        ),
    }
}

#[cfg(any(feature = "wav", feature = "vorbis"))]
fn streaming_clip_bytes<'a>(
    path: &std::path::Path,
    encoded: Option<&'a [u8]>,
) -> Result<Cow<'a, [u8]>, AudioError> {
    match encoded {
        Some(encoded) => Ok(Cow::Borrowed(encoded)),
        None => std::fs::read(path)
            .map(Cow::Owned)
            .map_err(AudioError::from),
    }
}

#[cfg(any(feature = "wav", feature = "vorbis"))]
fn decode_all<D: AudioDecoder>(
    mut decoder: D,
    output_sample_rate: u32,
) -> Result<ResolvedClipData, AudioError> {
    let sample_rate = decoder.sample_rate();
    let channels = decoder.channels();
    validate_render_format(sample_rate, channels, output_sample_rate)?;
    let channels_usize = usize::from(channels);
    let mut samples = if let Some(total_frames) = decoder.total_frames() {
        let total_samples = total_frames
            .checked_mul(u64::from(channels))
            .and_then(|samples| usize::try_from(samples).ok())
            .ok_or_else(|| AudioError::Decode("streaming clip is too large".to_string()))?;
        let max_frames = usize::try_from(total_frames)
            .map_err(|_| AudioError::Decode("streaming clip is too large".to_string()))?;
        let mut output = vec![0.0; total_samples];
        let decoded_frames = decoder.decode(&mut output, max_frames);
        output.truncate(decoded_frames * channels_usize);
        output
    } else {
        let mut output = Vec::new();
        let mut chunk = vec![0.0; 4096 * channels_usize];
        loop {
            let decoded_frames = decoder.decode(&mut chunk, 4096);
            if decoded_frames == 0 {
                break;
            }
            output.extend_from_slice(&chunk[..decoded_frames * channels_usize]);
        }
        output
    };
    samples.shrink_to_fit();
    Ok(ResolvedClipData {
        data: Arc::from(samples.into_boxed_slice()),
        sample_rate,
        channels,
        source: VoiceSource::Streaming,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_factories_keep_the_requested_shape() {
        assert_eq!(Fade::ease_in(0.5).shape, crate::FadeShape::EaseIn);
        assert_eq!(Fade::ease_out(0.5).shape, crate::FadeShape::EaseOut);
        assert_eq!(Fade::s_curve(0.5).shape, crate::FadeShape::SCurve);
    }

    #[test]
    fn play_rejects_nine_channel_clips_before_enqueueing() {
        let config = crate::AudioConfig::default();
        let (sender, receiver) = crossbeam_channel::bounded(1);
        let mut state = AudioState::new(sender, &config);
        let clip = AudioClip::buffered(vec![0.0; 9].into(), 48_000, 9, 1, 0.0);

        let error = state.play(&clip, &PlayOptions::default()).unwrap_err();

        assert!(matches!(
            error,
            AudioError::TooManyChannels {
                channels: 9,
                max_channels: 8
            }
        ));
        assert!(receiver.is_empty());
        assert_eq!(state.diagnostics().voices_rejected, 1);
    }

    #[test]
    fn play_rejects_five_times_source_rate_before_enqueueing() {
        let config = crate::AudioConfig::default();
        let (sender, receiver) = crossbeam_channel::bounded(1);
        let mut state = AudioState::new(sender, &config);
        let clip = AudioClip::buffered(vec![0.0].into(), 240_000, 1, 1, 0.0);

        let error = state.play(&clip, &PlayOptions::default()).unwrap_err();

        assert!(matches!(
            error,
            AudioError::SampleRateRatioExceeded {
                ratio,
                max_ratio: 4.0
            } if ratio == 5.0
        ));
        assert!(receiver.is_empty());
        assert_eq!(state.diagnostics().voices_rejected, 1);
    }
}
