use serde::{Deserialize, Serialize};

/// How hard a lighting bake works: the `LightingBakeProfileAsset` data asset.
/// One seed always bakes the same lighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LightingBakeProfile {
    /// Paths traced from each probe.
    pub samples: u32,
    /// The most diffuse reflections a path takes.
    pub bounces: u32,
    pub seed: u64,
    pub lightmap_texels_per_unit: u32,
    pub lightmap_max_size: u32,
    pub denoise_lightmaps: bool,
}

impl Default for LightingBakeProfile {
    fn default() -> Self {
        Self {
            samples: 256,
            bounces: 3,
            seed: 0,
            lightmap_texels_per_unit: 16,
            lightmap_max_size: 1024,
            denoise_lightmaps: true,
        }
    }
}

impl LightingBakeProfile {
    /// The `type` an `.acaciadata` file names to hold a profile.
    #[doc(hidden)]
    pub const DATA_TYPE: &'static str = "LightingBakeProfileAsset";

    /// Whether the profile traces at least one path per probe.
    #[doc(hidden)]
    pub fn is_valid(&self) -> bool {
        self.samples > 0
            && self.lightmap_texels_per_unit > 0
            && (1..=crate::MAX_LIGHTMAP_SIZE).contains(&self.lightmap_max_size)
    }
}
