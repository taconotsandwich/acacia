use crate::VoiceSend;
use acacia_audio_effects::DspEffectConfig;
use acacia_audio_effects::DspEffectKind;
use acacia_audio_effects::DspValue;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EffectDefinition {
    BuiltIn(DspEffectConfig),
    Registered { processor: String },
}

impl EffectDefinition {
    pub fn kind(&self) -> DspEffectKind {
        match self {
            Self::BuiltIn(config) => config.kind(),
            Self::Registered { .. } => DspEffectKind::Custom,
        }
    }

    pub fn builtin(&self) -> Option<&DspEffectConfig> {
        match self {
            Self::BuiltIn(config) => Some(config),
            Self::Registered { .. } => None,
        }
    }
}

impl From<DspEffectConfig> for EffectDefinition {
    fn from(config: DspEffectConfig) -> Self {
        Self::BuiltIn(config)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectPreset {
    pub effect: EffectDefinition,
    #[serde(default)]
    pub parameters: Vec<(usize, DspValue<'static>)>,
    #[serde(default)]
    pub bypass: bool,
}

impl From<DspEffectConfig> for EffectPreset {
    fn from(effect: DspEffectConfig) -> Self {
        Self {
            effect: effect.into(),
            parameters: Vec::new(),
            bypass: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioPreset {
    pub effects: Vec<EffectPreset>,
    pub sends: Vec<VoiceSend>,
    /// Slots in order; `None` preserves an empty slot without shifting later slots.
    pub modulators: Vec<Option<crate::Modulator>>,
}

pub trait EffectDefinitionInternal: Sized {
    fn owned_bytes(&self) -> usize;
}

impl EffectDefinitionInternal for EffectDefinition {
    fn owned_bytes(&self) -> usize {
        match self {
            Self::Registered { processor } => processor.len(),
            #[cfg(feature = "convolution")]
            Self::BuiltIn(DspEffectConfig::ConvolutionReverb { ir, .. }) => ir.len(),
            _ => 0,
        }
    }
}
