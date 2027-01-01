use std::borrow::Cow;

use serde::{Deserialize, Serialize};

/// What places a voice between the speakers, by its registered name: one of
/// the engine's own, or one an audio plugin registers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AudioSpatializer(Cow<'static, str>);

impl AudioSpatializer {
    /// Equal-power panning between the speakers.
    pub const PANNING: Self = Self(Cow::Borrowed("panning"));
    /// Binaural rendering for headphones with measured head responses.
    pub const HRTF: Self = Self(Cow::Borrowed("hrtf"));

    /// The spatializer registered as `name`.
    pub fn new(name: impl Into<String>) -> Self {
        Self(Cow::Owned(name.into()))
    }

    /// The name it is registered under.
    pub fn name(&self) -> &str {
        &self.0
    }
}

impl Default for AudioSpatializer {
    fn default() -> Self {
        Self::PANNING
    }
}

#[cfg(test)]
#[path = "../tests/spatial/spatializer.rs"]
mod tests;
