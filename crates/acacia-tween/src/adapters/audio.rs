use super::AdapterTarget;
use crate::{TweenError, TweenOutcome, TweenTarget, TweenValue, TweenValueKind};
use acacia_audio::{AudioState, Fade, VoiceId, VoiceMonitor, VoiceState};
use acacia_ecs::World;

impl TweenTarget<f32> {
    pub fn audio_volume(voice: VoiceId) -> Self {
        Self::adapter(AdapterTarget::AudioVolume { voice: voice.0 })
    }

    pub fn audio_pitch(voice: VoiceId) -> Self {
        Self::adapter(AdapterTarget::AudioPitch { voice: voice.0 })
    }
}

#[derive(Debug)]
pub(crate) struct AudioTarget {
    voice: VoiceId,
    pitch: bool,
    monitor: VoiceMonitor,
}

impl AudioTarget {
    pub(super) fn resolve(
        world: &World,
        target: &AdapterTarget,
        kind: TweenValueKind,
    ) -> Result<Self, TweenError> {
        if kind != TweenValueKind::Scalar {
            return Err(TweenError::TypeMismatch);
        }
        let (voice, pitch) = match *target {
            AdapterTarget::AudioVolume { voice } => (VoiceId(voice), false),
            AdapterTarget::AudioPitch { voice } => (VoiceId(voice), true),
            _ => return Err(TweenError::TypeMismatch),
        };
        let state = world
            .get_resource::<AudioState>()
            .ok_or(TweenError::MissingBinding)?;
        let monitor = state
            .voice_monitor(voice)
            .ok_or(TweenError::MissingBinding)?;
        let target = Self {
            voice,
            pitch,
            monitor,
        };
        target
            .validate(&state)
            .map_err(|_| TweenError::MissingBinding)?;
        Ok(target)
    }

    fn validate(&self, state: &AudioState) -> Result<(), TweenOutcome> {
        if state.voice_state(self.voice) == VoiceState::Inactive
            || state.voice_monitor(self.voice).as_ref() != Some(&self.monitor)
        {
            Err(TweenOutcome::TargetDestroyed)
        } else {
            Ok(())
        }
    }

    pub(super) fn accepts(&self, value: TweenValue) -> bool {
        matches!(value, TweenValue::F32(v) if v.is_finite() && if self.pitch { v > 0. } else { v >= 0. })
    }

    pub(super) fn read(&self, world: &World) -> Result<TweenValue, TweenOutcome> {
        let state = world
            .get_resource::<AudioState>()
            .ok_or(TweenOutcome::TargetDestroyed)?;
        self.validate(&state)?;
        let value = if self.pitch {
            state.voice_playback_rate(self.voice)
        } else {
            state.voice_volume(self.voice)
        };
        value
            .map(TweenValue::F32)
            .ok_or(TweenOutcome::TargetDestroyed)
    }

    pub(super) fn write(&self, world: &mut World, value: TweenValue) -> Result<(), TweenOutcome> {
        let TweenValue::F32(value) = value else {
            return Err(TweenOutcome::BindingInvalidated);
        };
        if !value.is_finite() {
            return Err(TweenOutcome::BindingInvalidated);
        }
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
