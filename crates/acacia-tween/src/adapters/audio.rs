use super::AdapterTarget;
use crate::{TweenError, TweenOutcome, TweenTarget};
use acacia_audio::{AudioPlaybackState, AudioState, AudioVoiceId, Fade, VoiceMonitor};
use acacia_ecs::World;
use acacia_value::{Value, ValueShape};

impl TweenTarget<f32> {
    pub fn audio_volume(voice: AudioVoiceId) -> Self {
        Self::adapter(AdapterTarget::AudioVolume { voice: voice.0 })
    }

    pub fn audio_pitch(voice: AudioVoiceId) -> Self {
        Self::adapter(AdapterTarget::AudioPitch { voice: voice.0 })
    }
}

#[derive(Debug)]
pub(crate) struct AudioTarget {
    voice: AudioVoiceId,
    pitch: bool,
    monitor: VoiceMonitor,
}

impl AudioTarget {
    pub(super) fn resolve(world: &World, target: &AdapterTarget, shape: ValueShape) -> Result<Self, TweenError> {
        if shape != ValueShape::Float {
            return Err(TweenError::TypeMismatch);
        }
        let (voice, pitch) = match *target {
            AdapterTarget::AudioVolume { voice } => (AudioVoiceId(voice), false),
            AdapterTarget::AudioPitch { voice } => (AudioVoiceId(voice), true),
            _ => return Err(TweenError::TypeMismatch),
        };
        let state = world.get_resource::<AudioState>().ok_or(TweenError::MissingBinding)?;
        let monitor = state.voice_monitor(voice).ok_or(TweenError::MissingBinding)?;
        let target = Self { voice, pitch, monitor };
        target.validate(&state).map_err(|_| TweenError::MissingBinding)?;
        Ok(target)
    }

    fn validate(&self, state: &AudioState) -> Result<(), TweenOutcome> {
        if state.voice_state(self.voice) == AudioPlaybackState::Inactive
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
        let state = world
            .get_resource::<AudioState>()
            .ok_or(TweenOutcome::TargetDestroyed)?;
        self.validate(&state)?;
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
        let state = world
            .get_resource_mut::<AudioState>()
            .ok_or(TweenOutcome::TargetDestroyed)?;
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
            state.set_volume(self.voice, value, Fade::linear(0.))
        };
        result.map_err(|_| TweenOutcome::BindingInvalidated)
    }
}
