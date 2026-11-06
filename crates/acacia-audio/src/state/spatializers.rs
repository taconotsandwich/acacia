use super::AudioState;
use crate::{
    AudioError,
    spatial::hrtf::{self, HrtfSpatializer, Spatializer},
};
use std::collections::HashMap;

type Factory = Box<dyn Fn(u32) -> Result<Box<dyn HrtfSpatializer>, AudioError> + Send + Sync>;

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
    ) -> Result<Option<Box<dyn HrtfSpatializer>>, AudioError> {
        let Some(name) = selection.or(self.default.as_deref()) else {
            return Ok(None);
        };
        match name {
            "panning" => Ok(Some(hrtf::build(Spatializer::Panning, sample_rate))),
            #[cfg(feature = "hrtf")]
            "hrtf" => Ok(Some(Box::new(hrtf::MeasuredHrtf::new(
                hrtf::HrtfDataset::kemar(sample_rate)?,
            )))),
            _ => self.factories.get(name).ok_or_else(|| unknown(name))?(sample_rate).map(Some),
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
        if name.trim().is_empty() || name == "panning" || name == "hrtf" {
            return Err(AudioError::InvalidParameter {
                name: "spatializer",
                reason: "name must be non-empty and cannot replace a built-in",
            });
        }
        self.spatializers.factories.insert(name, Box::new(factory));
        Ok(())
    }

    /// Select the default for subsequent spatial voices. None uses AudioConfig.
    pub fn set_default_spatializer(&mut self, name: Option<&str>) -> Result<(), AudioError> {
        if let Some(name) = name {
            if !self.spatializers.contains(name) {
                return Err(unknown(name));
            }
        }
        self.spatializers.default = name.map(str::to_owned);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/state_spatializers.rs"]
mod tests;
