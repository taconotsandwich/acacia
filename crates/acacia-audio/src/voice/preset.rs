use crate::{DspEffectConfig, VoiceSend};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectPreset {
    pub effect: DspEffectConfig,
    #[serde(default)]
    pub parameters: Vec<(usize, f32)>,
    #[serde(default)]
    pub bypass: bool,
}

impl EffectPreset {
    pub(crate) fn parameter_values(&self) -> Result<Vec<f32>, crate::AudioError> {
        let invalid = || crate::AudioError::InvalidParameter {
            name: "preset parameters",
            reason: "requires finite built-in values and at most 64 edits of known parameters",
        };
        if self.parameters.len() > 64 {
            return Err(invalid());
        }
        let params = self.effect.kind().params();
        let mut values = self.effect.with_parameters(|values| {
            values
                .iter()
                .enumerate()
                .map(|(index, &value)| {
                    if !value.is_finite() {
                        return Err(invalid());
                    }
                    crate::dsp::clamp_param(params, index, value.into()).ok_or_else(invalid)
                })
                .collect::<Result<Vec<_>, _>>()
        })?;
        for &(index, value) in &self.parameters {
            if !value.is_finite() {
                return Err(invalid());
            }
            let value = crate::dsp::clamp_param(params, index, value.into()).ok_or_else(invalid)?;
            *values.get_mut(index).ok_or_else(invalid)? = value;
        }
        Ok(values)
    }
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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioPreset {
    pub effects: Vec<EffectPreset>,
    pub sends: Vec<VoiceSend>,
    /// Slots in order; `None` preserves an empty slot without shifting later slots.
    pub modulators: Vec<Option<crate::Modulator>>,
}
