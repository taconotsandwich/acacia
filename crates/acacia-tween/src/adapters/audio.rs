use super::AdapterTarget;
use crate::{TweenError, TweenOutcome, TweenTarget};
use acacia_audio::engine::AudioState;
use acacia_audio::engine::RawId as _;
use acacia_audio::{Audio, AudioFade, AudioPlaybackState, AudioVoice, AudioVoiceId, AudioVoiceMonitor};
use acacia_ecs::World;
use acacia_value::{Value, ValueShape};

impl TweenTarget<f32> {
    /// The linear volume of `voice`.
    pub fn audio_volume(voice: AudioVoice) -> Self {
        Self::adapter(AdapterTarget::AudioVolume {
            voice: voice.id().raw(),
        })
    }

    /// The playback rate of `voice`, which changes its pitch.
    pub fn audio_pitch(voice: AudioVoice) -> Self {
        Self::adapter(AdapterTarget::AudioPitch {
            voice: voice.id().raw(),
        })
    }
}

#[derive(Debug)]
pub(crate) struct AudioTarget {
    voice: AudioVoiceId,
    pitch: bool,
    monitor: AudioVoiceMonitor,
}

impl AudioTarget {
    pub(super) fn resolve(world: &World, target: &AdapterTarget, shape: ValueShape) -> Result<Self, TweenError> {
        if shape != ValueShape::Float {
            return Err(TweenError::TypeMismatch);
        }
        let (voice, pitch) = match *target {
            AdapterTarget::AudioVolume { voice } => (AudioVoiceId::from_raw(voice), false),
            AdapterTarget::AudioPitch { voice } => (AudioVoiceId::from_raw(voice), true),
            _ => return Err(TweenError::TypeMismatch),
        };
        let audio = world.get_resource::<Audio>().ok_or(TweenError::MissingBinding)?;
        let state = AudioState::of(&audio);
        let monitor = state.voice_monitor(voice).ok_or(TweenError::MissingBinding)?;
        let target = Self { voice, pitch, monitor };
        target.validate(state).map_err(|_| TweenError::MissingBinding)?;
        Ok(target)
    }

    fn validate(&self, state: &AudioState) -> Result<(), TweenOutcome> {
        if state.voice_state(self.voice) == AudioPlaybackState::Invalid
            || state.voice_monitor(self.voice).as_ref() != Some(&self.monitor)
        {
            Err(TweenOutcome::TargetDestroyed)
        } else {
            Ok(())
        }
    }

    pub(super) fn accepts(&self, value: Value) -> bool {
        value
            .as_finite_f32()
            .is_some_and(|v| if self.pitch { v > 0. } else { v >= 0. })
    }

    pub(super) fn read(&self, world: &World) -> Result<Value, TweenOutcome> {
        let audio = world.get_resource::<Audio>().ok_or(TweenOutcome::TargetDestroyed)?;
        let state = AudioState::of(&audio);
        self.validate(state)?;
        let value = if self.pitch {
            state.voice_playback_rate(self.voice)
        } else {
            state.voice_volume(self.voice)
        };
        value.map(Value::from_f32).ok_or(TweenOutcome::TargetDestroyed)
    }

    pub(super) fn write(&self, world: &mut World, value: Value) -> Result<(), TweenOutcome> {
        let Some(value) = value.as_finite_f32() else {
            return Err(TweenOutcome::BindingInvalidated);
        };
        // Explicit endpoints are validated by accepts; finite easing overshoot
        // is constrained here, at the property boundary.
        let value = value.max(if self.pitch { f32::MIN_POSITIVE } else { 0. });
        let mut audio = world.get_resource_mut::<Audio>().ok_or(TweenOutcome::TargetDestroyed)?;
        let state = AudioState::of_mut(&mut audio);
        self.validate(state)?;
        let previous = if self.pitch {
            state.voice_playback_rate(self.voice)
        } else {
            state.voice_volume(self.voice)
        };
        // Captures and hierarchy passes can sample the same boundary repeatedly.
        // Avoid repeating an identical command on the audio transport.
        if previous == Some(value) {
            return Ok(());
        }
        let result = if self.pitch {
            state.set_playback_rate(self.voice, value)
        } else {
            state.set_volume(self.voice, value, AudioFade::linear(0.))
        };
        result.map_err(|_| TweenOutcome::BindingInvalidated)
    }
}
