use super::{FromFfi, IntoFfi};
use acacia_audio_clock::{EffectHandle, EffectTarget};
use acacia_audio_core::AudioError;
use acacia_audio_core::BusId;
use acacia_audio_core::VoiceId;
use acacia_scripting_core::FfiAudioEffectHandle;

impl IntoFfi<FfiAudioEffectHandle> for EffectHandle {
    fn into_ffi(self) -> FfiAudioEffectHandle {
        let handle = self;
        let (target_kind, target_id) = match handle.target {
            EffectTarget::Bus(bus) => (0, bus.0),
            EffectTarget::Voice(voice) => (1, voice.0),
        };
        FfiAudioEffectHandle {
            generation: handle.generation,
            target_id,
            slot: handle.slot as u32,
            target_kind,
        }
    }
}

impl FromFfi<FfiAudioEffectHandle> for EffectHandle {
    fn from_ffi(handle: FfiAudioEffectHandle) -> Result<Self, AudioError> {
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
