use crate::state::source_tracking::AudioSourceTrackingInternal as _;
use acacia_audio_mixer::clock::deadline::ScheduledTimeInternal;
use acacia_audio_mixer::clock::dsp_clock::DspClockInternal;
use acacia_audio_mixer::voice::pool::VoicePoolInternal;
use glam::Vec3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::AudioSourceDomain;
use super::oscillator::StartSource;
use super::{AudioSourceKey, AudioState, TrackedVoice};
use acacia_audio_core::{AudioClip, AudioClipData, AudioError, VoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::voice::fade::Fade;
use acacia_audio_mixer::voice::scoring::VirtualVoice;
use acacia_audio_mixer::voice::source::VoiceState;
use acacia_audio_mixer::{state::options::Placement, state::options::PlayOptions};
use acacia_audio_spatial::SpatialParams;

#[cfg(feature = "test-support")]
pub mod command;

#[cfg(not(feature = "test-support"))]
mod command;

pub mod group;

#[cfg(feature = "test-support")]
pub mod prepare;

#[cfg(not(feature = "test-support"))]
mod prepare;

pub mod transition;

const MIN_PLAYBACK_RATE: f32 = 1.0 / 16.0;
const MAX_PLAYBACK_RATE: f32 = 4.0;

impl AudioState {
    pub fn play(
        &mut self,
        source: &(impl crate::AudioPlayable + ?Sized),
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        source.play_on(self, options)
    }

    pub(crate) fn play_source(
        &mut self,
        source: StartSource<'_>,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        options.concurrency.validate()?;
        self.reconcile_voices();
        let storage = self.tracked_voices.prepare_growth(1, &self.memory())?;
        let sources = self.tracked_audio_sources.prepare(
            placement_details(options.placement).1.into_iter(),
            &self.memory(),
        )?;
        let mut prepared = self.prepare_source(source, options, false)?;
        match self.send_concurrent_start(
            prepared.allocation.id,
            prepared.command.take().expect("prepared voice"),
            &options.concurrency,
            None,
        ) {
            Ok(ducking) => {
                prepared.tracked.ducking_sent = ducking.envelope.target;
                prepared.tracked.ducking = ducking;
                self.tracked_voices.commit_growth(storage);
                self.tracked_audio_sources.commit(sources);
                let id = self.accept_voice(prepared);
                self.refresh_voice_concurrency();
                Ok(id)
            }
            Err(error) => {
                self.voice_pool.rollback(prepared.allocation);
                Err(error)
            }
        }
    }

    fn play_source_with_gate(
        &mut self,
        source: StartSource<'_>,
        options: &impl crate::preset::PlayPresetOptions,
        key_off: bool,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<VoiceId, AudioError> {
        self.reconcile_voices();
        let storage = self.tracked_voices.prepare_growth(1, &self.memory())?;
        let sources = self.tracked_audio_sources.prepare(
            placement_details(options.borrow().placement).1.into_iter(),
            &self.memory(),
        )?;
        let mut prepared = self.prepare_source(source, options, key_off)?;
        prepared.set_ducking(ducking);
        if self
            .try_send(prepared.command.take().expect("prepared start"))
            .is_err()
        {
            self.voice_pool.rollback(prepared.allocation);
            return Err(AudioError::CommandQueueFull);
        }
        self.tracked_voices.commit_growth(storage);
        self.tracked_audio_sources.commit(sources);
        Ok(self.accept_voice(prepared))
    }

    fn accept_voice(&mut self, prepared: prepare::PreparedVoice) -> VoiceId {
        let voice_id = prepared.allocation.id;
        self.tracked_voices
            .insert_reserved(voice_id, prepared.tracked);
        if let Some(source) = prepared.tracked_source {
            self.tracked_audio_sources.push(&source, voice_id);
        }
        voice_id
    }

    pub fn key_off(&self, voice_id: VoiceId) -> Result<(), AudioError> {
        self.send_control(AudioCommand::KeyOffVoice { voice_id })
    }

    pub fn stop(&mut self, voice_id: VoiceId, fade: Fade) -> Result<(), AudioError> {
        fade.validate()?;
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

    /// Fade out at an absolute sample or retained musical position. Fixed
    /// stops at/before fixed starts cancel immediately; musical deadlines wait
    /// until due, allowing tempo edits to change their order before playback.
    pub fn stop_at(
        &self,
        voice_id: VoiceId,
        at: acacia_audio_mixer::clock::ScheduledTime,
        fade: Fade,
    ) -> Result<(), AudioError> {
        at.validate(self)?;
        fade.validate()?;
        self.send_control(AudioCommand::StopVoiceAt { voice_id, at, fade })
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

    /// Change source speed and pitch together, clamped to 1/16..=4.
    /// Independent tempo and transposition are controlled by `set_time_stretch`.
    pub fn set_playback_rate(
        &mut self,
        voice_id: VoiceId,
        playback_rate: f32,
    ) -> Result<(), AudioError> {
        validate_positive(playback_rate, "playback_rate")?;
        let playback_rate = playback_rate.clamp(MIN_PLAYBACK_RATE, MAX_PLAYBACK_RATE);
        self.send_control(AudioCommand::SetVoicePlaybackRate {
            voice_id,
            playback_rate,
        })?;
        if let Some(voice) = self.find_voice_mut(voice_id) {
            voice.playback_rate = playback_rate;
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
        if let Some(tracked) = self.tracked_voices.get(&voice_id) {
            let state = tracked.monitor.read().state;
            if state.is_terminal() {
                return VoiceState::Inactive;
            }
            if state == acacia_audio_mixer::voice::monitor::PlaybackState::Virtualized
                && self
                    .find_voice(voice_id)
                    .is_some_and(|voice| voice.state == VoiceState::Playing)
            {
                return VoiceState::Virtualized;
            }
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
        if self.find_voice(voice_id).is_none()
            && self
                .tracked_voices
                .get(&voice_id)
                .is_none_or(|voice| voice.monitor.read().state.is_terminal())
        {
            return Err(AudioError::NoVoiceSlot);
        }
        let pose = source.and_then(|key| self.source_poses.get(&key));
        let position = pose.map_or(position.unwrap_or(Vec3::ZERO), |pose| pose.position);
        let source_rotation = pose.map_or(glam::Quat::IDENTITY, |pose| pose.rotation);
        if !position.is_finite() {
            return Err(AudioError::InvalidParameter {
                name: "position",
                reason: "must be finite",
            });
        }
        let already_attached = source.is_some_and(|key| {
            self.tracked_audio_sources
                .get(&key)
                .is_some_and(|voices| voices.contains(&voice_id))
        });
        let sources = self.tracked_audio_sources.prepare(
            source.filter(|_| !already_attached).into_iter(),
            &self.memory(),
        )?;
        self.send_control(AudioCommand::SetVoicePosition {
            voice_id,
            position,
            source_rotation: Some(source_rotation),
        })?;
        self.tracked_audio_sources.commit(sources);
        self.tracked_audio_sources.retain(|key, voices| {
            if Some(*key) == source {
                return true;
            }
            voices.retain(|id| *id != voice_id);
            !voices.is_empty()
        });
        if let Some(source) = source.filter(|_| !already_attached) {
            self.tracked_audio_sources.push(&source, voice_id);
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

    pub fn voice_playback_rate(&self, voice_id: VoiceId) -> Option<f32> {
        self.find_voice(voice_id).map(|voice| voice.playback_rate)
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
            .or_else(|| {
                self.tracked_voices
                    .get(&voice_id)?
                    .transition_source
                    .as_ref()
            })
    }

    pub(super) fn find_voice_mut(&mut self, voice_id: VoiceId) -> Option<&mut VirtualVoice> {
        self.voice_pool
            .virtual_voices
            .iter_mut()
            .find(|voice| voice.id == voice_id)
            .or_else(|| {
                self.tracked_voices
                    .get_mut(&voice_id)?
                    .transition_source
                    .as_mut()
            })
    }
}

fn validate_options(options: &PlayOptions) -> Result<(), AudioError> {
    options.cone.map_or(
        Ok(()),
        acacia_audio_spatial::spatial::cone::DirectionalCone::validate,
    )?;
    options.occlusion.validate()?;
    validate_non_negative(options.volume, "volume")?;
    validate_positive(options.playback_rate, "playback_rate")?;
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
test_access! {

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
pub(crate) mod tests;

pub trait AudioStateInternal: Sized {
    fn play_event_voice(
        &mut self,
        clip: &AudioClip,
        options: &impl crate::preset::PlayPresetOptions,
        key_off: bool,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<VoiceId, AudioError>;

    fn set_event_ducking(
        &self,
        voice_id: VoiceId,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<(), AudioError>;
}

impl AudioStateInternal for AudioState {
    fn play_event_voice(
        &mut self,
        clip: &AudioClip,
        options: &impl crate::preset::PlayPresetOptions,
        key_off: bool,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<VoiceId, AudioError> {
        self.play_source_with_gate(StartSource::Clip(clip), options, key_off, ducking)
    }

    fn set_event_ducking(
        &self,
        voice_id: VoiceId,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<(), AudioError> {
        self.send_control(AudioCommand::SetVoiceDucking {
            voice_id,
            gain: ducking.target,
            fade: ducking.fade,
            dsp_sample: ducking.dsp_sample,
        })
    }
}

#[cfg(test)]
#[path = "../tests/spatial/attenuation_control.rs"]
mod attenuation_control_tests;
