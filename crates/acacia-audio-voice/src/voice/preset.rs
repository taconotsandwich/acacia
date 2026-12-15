use crate::voice::routing::VoiceSend;
use acacia_audio_core::AudioError;
use acacia_audio_effects::dsp::{MAX_DSP_DATA_BYTES, MAX_DSP_PARAMETERS};
use acacia_audio_effects::{
    AudioEffectKind, DspEffectConfig, DspEffectConfigInternal, DspParam, DspValue, validate_processor_name,
};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EffectDefinition {
    BuiltIn(DspEffectConfig),
    Registered { processor: String },
}

impl EffectDefinition {
    pub fn kind(&self) -> AudioEffectKind {
        match self {
            Self::BuiltIn(config) => config.kind(),
            Self::Registered { .. } => AudioEffectKind::Custom,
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

impl EffectPreset {
    pub fn validate(&self) -> Result<(), AudioError> {
        if self.parameters.len() > MAX_DSP_PARAMETERS {
            return Err(invalid("at most 64 parameter edits are supported"));
        }
        for (index, value) in &self.parameters {
            if *index >= MAX_DSP_PARAMETERS {
                return Err(invalid("parameter index must be below 64"));
            }
            match value {
                DspValue::Float(value) if !value.is_finite() => {
                    return Err(invalid("float parameters must be finite"));
                }
                DspValue::Data(value) if value.len() > MAX_DSP_DATA_BYTES => {
                    return Err(invalid("parameter data exceeds the supported byte limit"));
                }
                _ => {}
            }
        }
        match &self.effect {
            EffectDefinition::BuiltIn(config) => {
                config.with_parameters(|values| {
                    if values.iter().any(|value| !value.is_finite()) {
                        return Err(invalid("configured parameters must be finite"));
                    }
                    Ok(())
                })?;
                self.validate_parameters(config.kind().params())
            }
            EffectDefinition::Registered { processor } => validate_processor_name(processor),
        }
    }

    pub fn validate_parameters(&self, parameters: &[DspParam]) -> Result<(), AudioError> {
        for (index, value) in &self.parameters {
            parameters
                .get(*index)
                .ok_or_else(|| invalid("unknown preset parameter"))?
                .clamp(value.borrowed())?;
        }
        Ok(())
    }
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "effect preset",
        reason,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioPreset {
    pub effects: Vec<EffectPreset>,
    pub sends: Vec<VoiceSend>,
    /// Slots in order; `None` preserves an empty slot without shifting later slots.
    pub modulators: Vec<Option<crate::voice::modulation::Modulator>>,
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
