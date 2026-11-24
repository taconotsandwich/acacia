use crate::*;
use acacia_audio_clock::{EffectHandle, EffectTarget};
use acacia_audio_core::AudioError;
use acacia_audio_core::BusId;
use acacia_audio_core::VoiceId;
use acacia_scripting_core::*;

impl From<EffectHandle> for FfiAudioEffectHandle {
    fn from(handle: EffectHandle) -> Self {
        let (target_kind, target_id) = match handle.target {
            EffectTarget::Bus(bus) => (0, bus.0),
            EffectTarget::Voice(voice) => (1, voice.0),
        };
        Self {
            generation: handle.generation,
            target_id,
            slot: handle.slot as u32,
            target_kind,
        }
    }
}

impl TryFrom<FfiAudioEffectHandle> for EffectHandle {
    type Error = AudioError;

    fn try_from(handle: FfiAudioEffectHandle) -> Result<Self, Self::Error> {
        let target = match handle.target_kind {
            0 => EffectTarget::Bus(BusId(handle.target_id)),
            1 => EffectTarget::Voice(VoiceId(handle.target_id)),
            _ => return Err(missing_effect()),
        };
        if handle.generation == 0 {
            return Err(missing_effect());
        }
        Ok(Self {
            target,
            slot: handle.slot as usize,
            generation: handle.generation,
        })
    }
}

pub fn missing_effect() -> AudioError {
    AudioError::InvalidParameter {
        name: "effect",
        reason: "no effect in slot",
    }
}
