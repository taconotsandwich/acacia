use super::{FromFfi, IntoFfi};
use crate::ffi_types::FfiAudioEffectHandle;
use acacia_audio_clock::{AudioEffect, AudioEffectTargetKind};
use acacia_audio_core::AudioBusId;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioVoiceId;

impl IntoFfi<FfiAudioEffectHandle> for AudioEffect {
    fn into_ffi(self) -> FfiAudioEffectHandle {
        let handle = self;
        let (target_kind, target_id) = match handle.target_kind {
            AudioEffectTargetKind::Bus(bus) => (0, bus.0),
            AudioEffectTargetKind::Voice(voice) => (1, voice.0),
        };
        FfiAudioEffectHandle {
            generation: handle.generation,
            target_id,
            slot: handle.slot as u32,
            target_kind,
        }
    }
}

impl FromFfi<FfiAudioEffectHandle> for AudioEffect {
    fn from_ffi(handle: FfiAudioEffectHandle) -> Result<Self, AudioError> {
        let target = match handle.target_kind {
            0 => AudioEffectTargetKind::Bus(AudioBusId(handle.target_id)),
            1 => AudioEffectTargetKind::Voice(AudioVoiceId(handle.target_id)),
            _ => return Err(missing_effect()),
        };
        if handle.generation == 0 {
            return Err(missing_effect());
        }
        Ok(Self {
            target_kind: target,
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
