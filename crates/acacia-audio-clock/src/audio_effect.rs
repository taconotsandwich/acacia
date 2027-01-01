use acacia_audio_core::{AudioBusId, AudioVoiceId};

/// What an effect is installed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum AudioEffectTargetKind {
    Bus(AudioBusId),
    Voice(AudioVoiceId),
}

/// One installed effect. The mixer and the voices give handles out; a handle
/// whose effect was removed or replaced answers an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct AudioEffect {
    #[serde(rename = "target")]
    pub(crate) target_kind: AudioEffectTargetKind,
    /// Stable storage slot for this installation, independent of processing position.
    pub(crate) slot: usize,
    pub(crate) generation: u64,
}

impl AudioEffect {
    /// The bus or voice the effect is installed on.
    pub const fn target_kind(&self) -> AudioEffectTargetKind {
        self.target_kind
    }
}

/// The storage a handle points at, for the tables that hold effects.
pub trait AudioEffectInternal {
    fn from_parts(target_kind: AudioEffectTargetKind, slot: usize, generation: u64) -> Self;

    fn slot(&self) -> usize;

    fn generation(&self) -> u64;
}

impl AudioEffectInternal for AudioEffect {
    fn from_parts(target_kind: AudioEffectTargetKind, slot: usize, generation: u64) -> Self {
        Self {
            target_kind,
            slot,
            generation,
        }
    }

    fn slot(&self) -> usize {
        self.slot
    }

    fn generation(&self) -> u64 {
        self.generation
    }
}
