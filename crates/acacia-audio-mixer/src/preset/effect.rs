use crate::effects::chain::PreparedEffect;
use crate::effects::chain::preparation::PreparedEffectInternal;
use acacia_audio_source_graph::{AudioEffectLookup, EffectPresetDefinitionInternal, PresetParameters};

use acacia_audio_core::{AudioError, AudioMemory, RenderLimits};
use acacia_audio_effects::AudioEffectConfigInternal;
use acacia_audio_voice::voice::preset::{AudioEffectPreset, EffectDefinition};

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "effect preset",
        reason,
    }
}

pub trait EffectPresetInternal: Sized {
    fn prepare(
        &self,
        processors: &dyn AudioEffectLookup,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<PreparedEffect, AudioError>;

    fn prepare_resolved(
        &self,
        parameters: &PresetParameters,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<PreparedEffect, AudioError>;
}

impl EffectPresetInternal for AudioEffectPreset {
    fn prepare(
        &self,
        processors: &dyn AudioEffectLookup,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<PreparedEffect, AudioError> {
        let parameters = self.resolve_parameters(Some(processors))?;
        self.prepare_resolved(&parameters, limits, rate, memory)
    }

    fn prepare_resolved(
        &self,
        parameters: &PresetParameters,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<PreparedEffect, AudioError> {
        self.validate()?;
        self.validate_parameters(parameters.descriptors())?;
        let mut effect = match &self.effect {
            EffectDefinition::BuiltIn(config) => PreparedEffect::from_config(config, limits, rate, memory)?,
            EffectDefinition::Registered { .. } => {
                let PresetParameters::Registered(factory) = parameters else {
                    return Err(invalid("registered preset requires a resolved factory"));
                };
                PreparedEffect::new(
                    factory.create(limits.max_frames, limits.out_channels, rate, memory)?,
                    memory,
                )?
            }
        };
        if let EffectDefinition::BuiltIn(config) = &self.effect {
            config.with_parameters(|values| {
                for (index, value) in values.iter().enumerate() {
                    if !effect.set_param(index, (*value).into()) {
                        return Err(invalid("prepared effect rejected its configuration"));
                    }
                }
                Ok(())
            })?;
        }
        for (index, value) in &self.parameters {
            let value = acacia_audio_effects::engine::clamp_value(
                effect
                    .effect()
                    .params()
                    .get(*index)
                    .ok_or_else(|| invalid("prepared effect has no such parameter"))?,
                acacia_audio_effects::engine::borrowed_value(value),
            )?;
            if !effect.set_param(*index, value) {
                return Err(invalid("prepared effect rejected preset parameters"));
            }
        }
        Ok(effect)
    }
}
