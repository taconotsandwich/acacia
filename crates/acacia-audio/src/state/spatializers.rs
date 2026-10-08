use super::AudioState;
use crate::{
    AudioError,
    spatial::hrtf::{self, HrtfSpatializer, Spatializer},
};
use std::collections::HashMap;

type RustFactory = Box<dyn Fn(u32) -> Result<Box<dyn HrtfSpatializer>, AudioError> + Send + Sync>;
enum Factory {
    Rust(RustFactory),
    Native(
        crate::processor::AudioProcessorId,
        crate::processor::NativeSpatializerFactory,
    ),
}

#[derive(Default)]
pub(super) struct Spatializers {
    factories: HashMap<String, Factory>,
    default: Option<String>,
}

impl Spatializers {
    fn contains(&self, name: &str) -> bool {
        name == "panning"
            || (cfg!(feature = "hrtf") && name == "hrtf")
            || self.factories.contains_key(name)
    }

    pub(super) fn prepare(
        &self,
        selection: Option<&str>,
        sample_rate: u32,
        memory: &crate::AudioMemory,
    ) -> Result<Option<Box<crate::PreparedSpatializers>>, AudioError> {
        let Some(name) = selection.or(self.default.as_deref()) else {
            return Ok(None);
        };
        crate::PreparedSpatializers::new(|| self.prepare_one(name, sample_rate, memory), memory)
            .map(|mut prepared| {
                prepared.builtin = match name {
                    "panning" => Some(Spatializer::Panning),
                    "hrtf" => Some(Spatializer::Hrtf),
                    _ => None,
                };
                prepared.sample_rate = prepared.builtin.map(|_| sample_rate);
                Some(prepared)
            })
    }

    fn prepare_one(
        &self,
        name: &str,
        sample_rate: u32,
        memory: &crate::AudioMemory,
    ) -> Result<Box<dyn HrtfSpatializer>, AudioError> {
        match name {
            "panning" => hrtf::build(Spatializer::Panning, sample_rate, memory),
            #[cfg(feature = "hrtf")]
            "hrtf" => hrtf::build(Spatializer::Hrtf, sample_rate, memory),
            _ => match self.factories.get(name).ok_or_else(|| unknown(name))? {
                Factory::Rust(factory) => factory(sample_rate),
                Factory::Native(_, factory) => factory.create(sample_rate, memory),
            },
        }
    }
}

fn unknown(_name: &str) -> AudioError {
    AudioError::InvalidParameter {
        name: "spatializer",
        reason: "must name a registered spatializer with its build feature enabled",
    }
}

impl AudioState {
    /// Register a factory on the game side. Each play owns a fresh renderer at
    /// the actual output rate; its process/reset methods must be allocation-free.
    pub fn register_spatializer(
        &mut self,
        name: impl Into<String>,
        factory: impl Fn(u32) -> Result<Box<dyn HrtfSpatializer>, AudioError> + Send + Sync + 'static,
    ) -> Result<(), AudioError> {
        let name = name.into();
        validate_name(&name)?;
        if matches!(
            self.spatializers.factories.get(&name),
            Some(Factory::Native(..))
        ) {
            return Err(AudioError::InvalidParameter {
                name: "spatializer",
                reason: "unregister the native processor before replacing its spatializer",
            });
        }
        self.spatializers
            .factories
            .insert(name, Factory::Rust(Box::new(factory)));
        Ok(())
    }

    pub(crate) fn validate_native_spatializer_name(&self, name: &str) -> Result<(), AudioError> {
        validate_name(name)?;
        if self.spatializers.factories.contains_key(name) {
            return Err(AudioError::InvalidParameter {
                name: "spatializer",
                reason: "spatializer name is already registered",
            });
        }
        Ok(())
    }

    pub(crate) fn insert_native_spatializer(
        &mut self,
        id: crate::processor::AudioProcessorId,
        factory: crate::processor::NativeSpatializerFactory,
    ) {
        self.spatializers
            .factories
            .insert(factory.name().into(), Factory::Native(id, factory));
    }

    pub(crate) fn remove_native_spatializer(
        &mut self,
        id: crate::processor::AudioProcessorId,
        name: &str,
    ) {
        if matches!(self.spatializers.factories.get(name), Some(Factory::Native(current, _)) if *current == id)
        {
            self.spatializers.factories.remove(name);
            if self.spatializers.default.as_deref() == Some(name) {
                self.spatializers.default = None;
            }
        }
    }

    pub(crate) fn has_native_spatializer(
        &self,
        id: crate::processor::AudioProcessorId,
        name: &str,
    ) -> bool {
        matches!(self.spatializers.factories.get(name), Some(Factory::Native(current, _)) if *current == id)
    }

    /// Select the default for subsequent spatial voices. None uses AudioConfig.
    pub fn set_default_spatializer(&mut self, name: Option<&str>) -> Result<(), AudioError> {
        if let Some(name) = name
            && !self.spatializers.contains(name)
        {
            return Err(unknown(name));
        }
        self.spatializers.default = name.map(str::to_owned);
        Ok(())
    }
}

fn validate_name(name: &str) -> Result<(), AudioError> {
    if name.trim().is_empty()
        || name.len() > 256
        || name.contains('\0')
        || name == "panning"
        || name == "hrtf"
    {
        Err(AudioError::InvalidParameter {
            name: "spatializer",
            reason: "name must contain 1..256 bytes without NUL and cannot replace a built-in",
        })
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/state_spatializers.rs"]
mod tests;
