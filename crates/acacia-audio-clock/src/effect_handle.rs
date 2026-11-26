use acacia_audio_core::BusId;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum EffectTarget {
    Bus(BusId),
    Voice(acacia_audio_core::VoiceId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct EffectHandle {
    pub target: EffectTarget,
    /// Stable storage slot for this installation, independent of processing position.
    pub slot: usize,
    pub generation: u64,
}
