use serde::{Deserialize, Serialize};

/// How hard a lighting bake works: the `LightingBakeProfile` data asset.
/// One seed always bakes the same lighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LightingBakeProfile {
    /// Paths traced from each probe.
    pub samples: u32,
    /// The most diffuse reflections a path takes.
    pub bounces: u32,
    pub seed: u64,
}

impl Default for LightingBakeProfile {
    fn default() -> Self {
        Self {
            samples: 256,
            bounces: 3,
            seed: 0,
        }
    }
}

impl LightingBakeProfile {
    /// The `type` an `.acaciadata` file names to hold a profile.
    pub const DATA_TYPE: &'static str = "LightingBakeProfile";

    /// Whether the profile traces at least one path per probe.
    pub fn is_valid(&self) -> bool {
        self.samples > 0
    }
}
