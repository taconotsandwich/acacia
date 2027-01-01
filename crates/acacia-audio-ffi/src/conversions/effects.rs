use super::{FromFfi, IntoFfi};
use crate::ffi_types::FfiAudioEffectHandle;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::{AudioEffect, AudioEffectTargetKind};
use acacia_audio_core::AudioBusId;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;

impl IntoFfi<FfiAudioEffectHandle> for AudioEffect {
    fn into_ffi(self) -> FfiAudioEffectHandle {
        let handle = self;
        let (target_kind, target_id) = match handle.target_kind() {
            AudioEffectTargetKind::Bus(bus) => (0, bus.raw()),
            AudioEffectTargetKind::Voice(voice) => (1, voice.raw()),
        };
        FfiAudioEffectHandle {
            generation: handle.generation(),
            target_id,
            slot: handle.slot() as u32,
            target_kind,
        }
    }
}

impl FromFfi<FfiAudioEffectHandle> for AudioEffect {
    fn from_ffi(handle: FfiAudioEffectHandle) -> Result<Self, AudioError> {
        let target = match handle.target_kind {
            0 => AudioEffectTargetKind::Bus(AudioBusId::from_raw(handle.target_id)),
            1 => AudioEffectTargetKind::Voice(AudioVoiceId::from_raw(handle.target_id)),
            _ => return Err(missing_effect()),
        };
        if handle.generation == 0 {
            return Err(missing_effect());
        }
        Ok(Self::from_parts(target, handle.slot as usize, handle.generation))
    }
}

pub fn missing_effect() -> AudioError {
    AudioError::InvalidParameter {
        name: "effect",
        reason: "no effect in slot",
    }
}
