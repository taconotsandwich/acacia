use acacia_core::{FilterMode, TextureWrapMode};
use serde::{Deserialize, Serialize};

fn address_mode(wrap: TextureWrapMode) -> acacia_rhi::AddressMode {
    match wrap {
        TextureWrapMode::Repeat => acacia_rhi::AddressMode::Repeat,
        TextureWrapMode::Clamp => acacia_rhi::AddressMode::ClampToEdge,
        TextureWrapMode::Mirror => acacia_rhi::AddressMode::MirrorRepeat,
    }
}

fn default_linear_filter() -> FilterMode {
    FilterMode::Linear
}

/// Authored per-texture GPU sampler settings for a material texture slot.
/// Defaults to repeat wrap on both axes with linear mag/min/mip filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureSampler {
    #[serde(default)]
    pub wrap_u: TextureWrapMode,
    #[serde(default)]
    pub wrap_v: TextureWrapMode,
    #[serde(default = "default_linear_filter")]
    pub mag: FilterMode,
    #[serde(default = "default_linear_filter")]
    pub min: FilterMode,
    #[serde(default = "default_linear_filter")]
    pub mip: FilterMode,
}

impl Default for TextureSampler {
    fn default() -> Self {
        Self {
            wrap_u: TextureWrapMode::Repeat,
            wrap_v: TextureWrapMode::Repeat,
            mag: FilterMode::Linear,
            min: FilterMode::Linear,
            mip: FilterMode::Linear,
        }
    }
}

impl TextureSampler {
    /// Returns the GPU sampler descriptor matching these sampler settings.
    #[doc(hidden)]
    pub fn descriptor(&self) -> acacia_rhi::SamplerDescriptor {
        acacia_rhi::SamplerDescriptor {
            label: Some("material_texture_sampler".into()),
            address_mode_u: address_mode(self.wrap_u),
            address_mode_v: address_mode(self.wrap_v),
            mag_filter: self.mag,
            min_filter: self.min,
            mipmap_filter: self.mip,
            ..Default::default()
        }
    }
}
