use crate::dsp::chain::PreparedEffect;
use crate::dsp::chain::preparation::PreparedEffectInternal;
use crate::processor::shared::DspLookup;
use acacia_audio_effects::dsp::MAX_DSP_DATA_BYTES;
use acacia_audio_effects::dsp::MAX_DSP_PARAMETERS;

use crate::EffectDefinition;
use crate::EffectPreset;
use acacia_audio_core::RenderLimits;
use acacia_audio_effects::DspParam;
use acacia_audio_effects::DspValue;

use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_effects::DspEffectConfigInternal;

#[derive(Clone)]
pub enum PresetParameters {
    BuiltIn(acacia_audio_effects::DspEffectKind),
    Registered(acacia_audio_dsp::processor::NativeDspFactory),
}

impl std::fmt::Debug for PresetParameters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BuiltIn(kind) => f.debug_tuple("BuiltIn").field(kind).finish(),
            Self::Registered(factory) => {
                f.debug_tuple("Registered").field(&factory.name()).finish()
            }
        }
    }
}

impl PresetParameters {
    pub fn descriptors(&self) -> &[DspParam] {
        match self {
            Self::BuiltIn(kind) => kind.params(),
            Self::Registered(factory) => factory.parameters(),
        }
    }

    pub fn kind(&self) -> acacia_audio_effects::DspEffectKind {
        match self {
            Self::BuiltIn(kind) => *kind,
            Self::Registered(_) => acacia_audio_effects::DspEffectKind::Custom,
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
            EffectDefinition::Registered { processor } => {
                acacia_audio_dsp::processor::validate_name(processor)
            }
        }
    }

    fn validate_parameters(&self, parameters: &[DspParam]) -> Result<(), AudioError> {
        for (index, value) in &self.parameters {
            parameters
                .get(*index)
                .ok_or_else(|| invalid("unknown preset parameter"))?
                .clamp(value.borrowed())?;
        }
        Ok(())
    }
}
test_access! {

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "effect preset",
        reason,
    }
}
}

pub trait EffectPresetInternal: Sized {
    fn initial_value<'a>(
        &'a self,
        index: usize,
        descriptor: &'a DspParam,
    ) -> Result<DspValue<'a>, AudioError>;

    fn prepare(
        &self,
        processors: &dyn DspLookup,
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

    fn resolve_parameters(
        &self,
        processors: Option<&dyn DspLookup>,
    ) -> Result<PresetParameters, AudioError>;
}

impl EffectPresetInternal for EffectPreset {
    fn initial_value<'a>(
        &'a self,
        index: usize,
        descriptor: &'a DspParam,
    ) -> Result<DspValue<'a>, AudioError> {
        let value = if let Some((_, value)) = self
            .parameters
            .iter()
            .rev()
            .find(|(slot, _)| *slot == index)
        {
            value.borrowed()
        } else if let EffectDefinition::BuiltIn(config) = &self.effect {
            config
                .with_parameters(|values| values.get(index).copied())
                .map(DspValue::Float)
                .ok_or_else(|| invalid("missing configured preset parameter"))?
        } else {
            descriptor.default_value()
        };
        descriptor.clamp(value)
    }

    fn prepare(
        &self,
        processors: &dyn DspLookup,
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
            EffectDefinition::BuiltIn(config) => {
                PreparedEffect::from_config(config, limits, rate, memory)?
            }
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
            let value = effect
                .effect()
                .params()
                .get(*index)
                .ok_or_else(|| invalid("prepared effect has no such parameter"))?
                .clamp(value.borrowed())?;
            if !effect.set_param(*index, value) {
                return Err(invalid("prepared effect rejected preset parameters"));
            }
        }
        Ok(effect)
    }

    fn resolve_parameters(
        &self,
        processors: Option<&dyn DspLookup>,
    ) -> Result<PresetParameters, AudioError> {
        self.validate()?;
        let parameters = match &self.effect {
            EffectDefinition::BuiltIn(config) => PresetParameters::BuiltIn(config.kind()),
            EffectDefinition::Registered { processor } => PresetParameters::Registered(
                processors
                    .ok_or_else(|| invalid("registered preset requires a processor registry"))?
                    .dsp(processor)?,
            ),
        };
        self.validate_parameters(parameters.descriptors())?;
        Ok(parameters)
    }
}
