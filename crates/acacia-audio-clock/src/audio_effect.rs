use acacia_audio_core::AudioBusId;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum AudioEffectTargetKind {
    Bus(AudioBusId),
    Voice(acacia_audio_core::AudioVoiceId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct AudioEffect {
    #[serde(rename = "target")]
    pub target_kind: AudioEffectTargetKind,
    /// Stable storage slot for this installation, independent of processing position.
    pub slot: usize,
    pub generation: u64,
}
