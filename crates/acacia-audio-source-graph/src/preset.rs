use acacia_audio_core::{AudioError, AudioMemory, RenderLimits};
use acacia_audio_dsp::processor::NativeEffectFactory;
use acacia_audio_effects::{
    AudioEffectConfigInternal, AudioEffectKind, AudioEffectParameterInfo, AudioEffectParameterValue,
    AudioEffectProcessor,
};
use acacia_audio_voice::voice::preset::{AudioEffectPreset, EffectDefinition};

#[derive(Clone)]
pub enum PresetParameters {
    BuiltIn(AudioEffectKind),
    Registered(NativeEffectFactory),
}

impl std::fmt::Debug for PresetParameters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BuiltIn(kind) => f.debug_tuple("BuiltIn").field(kind).finish(),
            Self::Registered(factory) => f.debug_tuple("Registered").field(&factory.name()).finish(),
        }
    }
}

impl PresetParameters {
    pub fn descriptors(&self) -> &[AudioEffectParameterInfo] {
        match self {
            Self::BuiltIn(kind) => acacia_audio_effects::engine::effect_params(*kind),
            Self::Registered(factory) => factory.parameters(),
        }
    }

    pub fn kind(&self) -> AudioEffectKind {
        match self {
            Self::BuiltIn(kind) => *kind,
            Self::Registered(_) => AudioEffectKind::Custom,
        }
    }
}

pub trait AudioEffectLookup {
    fn effect(&self, name: &str) -> Result<NativeEffectFactory, AudioError>;
}

pub trait EffectPresetDefinitionInternal: Sized {
    fn initial_value<'a>(
        &'a self,
        index: usize,
        descriptor: &'a AudioEffectParameterInfo,
    ) -> Result<AudioEffectParameterValue<'a>, AudioError>;

    fn resolve_parameters(&self, processors: Option<&dyn AudioEffectLookup>) -> Result<PresetParameters, AudioError>;

    fn prepare_resolved_effect(
        &self,
        parameters: &PresetParameters,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<Box<dyn AudioEffectProcessor>, AudioError>;
}

impl EffectPresetDefinitionInternal for AudioEffectPreset {
    fn initial_value<'a>(
        &'a self,
        index: usize,
        descriptor: &'a AudioEffectParameterInfo,
    ) -> Result<AudioEffectParameterValue<'a>, AudioError> {
        let value = if let Some((_, value)) = self.parameters.iter().rev().find(|(slot, _)| *slot == index) {
            acacia_audio_effects::engine::borrowed_value(value)
        } else if let EffectDefinition::BuiltIn(config) = &self.effect {
            config
                .with_parameters(|values| values.get(index).copied())
                .map(AudioEffectParameterValue::Float)
                .ok_or_else(|| invalid("missing configured preset parameter"))?
        } else {
            acacia_audio_effects::engine::default_value(descriptor)
        };
        acacia_audio_effects::engine::clamp_value(descriptor, value)
    }

    fn resolve_parameters(&self, processors: Option<&dyn AudioEffectLookup>) -> Result<PresetParameters, AudioError> {
        self.validate()?;
        let parameters = match &self.effect {
            EffectDefinition::BuiltIn(config) => PresetParameters::BuiltIn(config.kind()),
            EffectDefinition::Registered { processor } => PresetParameters::Registered(
                processors
                    .ok_or_else(|| invalid("registered preset requires a processor registry"))?
                    .effect(processor)?,
            ),
        };
        self.validate_parameters(parameters.descriptors())?;
        Ok(parameters)
    }

    fn prepare_resolved_effect(
        &self,
        parameters: &PresetParameters,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<Box<dyn AudioEffectProcessor>, AudioError> {
        self.validate()?;
        self.validate_parameters(parameters.descriptors())?;
        let mut effect = match &self.effect {
            EffectDefinition::BuiltIn(config) => config.build(limits.max_frames, limits.out_channels, rate, memory)?,
            EffectDefinition::Registered { .. } => {
                let PresetParameters::Registered(factory) = parameters else {
                    return Err(invalid("registered preset requires a resolved factory"));
                };
                factory.create(limits.max_frames, limits.out_channels, rate, memory)?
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

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "effect preset",
        reason,
    }
}

#[cfg(test)]
#[path = "tests/source_graph/preset.rs"]
mod tests;
