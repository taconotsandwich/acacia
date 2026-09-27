use crate::{DspEffectConfig, VoiceSend};

#[derive(Debug, Clone, PartialEq)]
pub struct EffectPreset {
    pub effect: DspEffectConfig,
    pub parameters: Vec<(usize, f32)>,
    pub bypass: bool,
}

impl From<DspEffectConfig> for EffectPreset {
    fn from(effect: DspEffectConfig) -> Self {
        Self {
            effect,
            parameters: Vec::new(),
            bypass: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct VoicePreset {
    pub effects: Vec<EffectPreset>,
    pub sends: Vec<VoiceSend>,
    /// Slots in order; `None` preserves an empty slot without shifting later slots.
    pub volume_modulators: Vec<Option<crate::VolumeModulator>>,
}
