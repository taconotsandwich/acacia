use acacia_rhi::TextureFormat;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

mod assembly;
mod compiler;
mod descriptor;
mod diagnostic;
mod error;
mod merge;
#[cfg(feature = "authoring")]
mod project_renderers;
mod registry;
mod rendering_path;
mod runtime;
pub mod settings;
#[cfg(feature = "authoring")]
mod target_check;
mod validation;

pub(crate) use assembly::switch_quality_level;
pub use assembly::{apply_authored_config, apply_renderer_settings, assemble_default_renderers, assemble_renderers};
pub use compiler::compile_authored_renderer;
pub(crate) use compiler::{renderer_integer, renderer_number};
pub use descriptor::RenderFeatureDescriptor;
pub use diagnostic::RenderFeatureDiagnostic;
pub use error::{FeatureSettingError, RenderConfigError};
pub use merge::{add_configured_feature, carry_over_features, merge_pipeline_config_into};
#[cfg(feature = "authoring")]
pub use project_renderers::{ProjectRendererCompileError, compile_project_renderers};
pub use registry::{RenderFeatureConstructorRegistry, apply_authored_pipeline};
pub use rendering_path::{authored_rendering_path, shape_for_rendering_path};
pub use runtime::{
    insert_renderer_feature, move_renderer_feature, remove_renderer_feature, renderer_feature_count,
    renderer_feature_info, renderer_setting_schema, set_renderer_feature_enabled, set_renderer_feature_setting,
};
#[cfg(feature = "authoring")]
pub use target_check::check_renderers_on_webgpu;
pub(crate) use validation::renderer_config_kind;
pub use validation::{is_2d_renderer_config, render_target_settings_from_config, validate_renderer_asset_type};

/// Deserialized pipeline configuration from a compiled renderer payload.
///
/// This is the engine-facing intermediate representation: the compiler
/// ([`compile_authored_renderer`]) translates authored renderer/feature assets
/// into it, and the managed full-replace path emits the same shape. Features are
/// keyed by their engine `id` (the `AcaciaRenderFeature::id`, e.g. `acacia::gbuffer`),
/// not by the authored asset type; the compiler translates each through the
/// descriptor its package registered, so the applied config speaks a single
/// vocabulary.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct AcaciaRendererConfig {
    #[serde(rename = "type", default)]
    pub asset_type: Option<String>,
    /// Authored 3D rendering path, a [`RenderingPath`](crate::RenderingPath)
    /// value. Only consumed for `AcaciaRenderer3DAsset` by the additive startup
    /// merge, which shapes the plugin-assembled pipeline for it. The 2D
    /// renderer is identified by `type = "AcaciaRenderer2DAsset"` instead of a
    /// path value.
    #[serde(default)]
    pub rendering_path: Option<i64>,
    /// The renderer settings of its camera kind, described by the schema
    /// the kind's package registered
    /// ([`RenderFeatureConstructorRegistry::register_renderer_settings`]).
    #[serde(default, skip_serializing_if = "acacia_binary::Table::is_empty")]
    pub settings: acacia_binary::Table,
    #[serde(default)]
    pub features: Vec<AcaciaRenderFeatureConfig>,
    /// Custom [`MaterialPassTag`](crate::material::MaterialPassTag) values this
    /// renderer draws in addition to [`MaterialPassTag::BUILT_IN`](crate::material::MaterialPassTag::BUILT_IN).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drawn_pass_tags: Vec<crate::material::MaterialPassTag>,
}

/// Supported HDR scene color target formats for project render target settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum HdrRenderTargetFormat {
    #[default]
    Rgba16Float = 0,
    Rgba32Float = 1,
    #[serde(rename = "rg11b10_ufloat")]
    Rg11B10Ufloat = 2,
}

impl HdrRenderTargetFormat {
    /// Every format variant in project settings ordinal order.
    pub const ALL: [Self; 3] = [Self::Rgba16Float, Self::Rgba32Float, Self::Rg11B10Ufloat];

    /// Authored enum variant name shown in project settings schemas.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rgba16Float => "Rgba16Float",
            Self::Rgba32Float => "Rgba32Float",
            Self::Rg11B10Ufloat => "Rg11B10Ufloat",
        }
    }

    /// Corresponding GPU texture format.
    #[must_use]
    pub const fn texture_format(self) -> TextureFormat {
        match self {
            Self::Rgba16Float => TextureFormat::Rgba16Float,
            Self::Rgba32Float => TextureFormat::Rgba32Float,
            Self::Rg11B10Ufloat => TextureFormat::Rg11b10Ufloat,
        }
    }
}

/// Supported LDR output target formats for project render target settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum LdrRenderTargetFormat {
    #[default]
    Rgba8UnormSrgb = 0,
    Bgra8UnormSrgb = 1,
    Rgba8Unorm = 2,
    Bgra8Unorm = 3,
}

impl LdrRenderTargetFormat {
    /// Every format variant in project settings ordinal order.
    pub const ALL: [Self; 4] = [
        Self::Rgba8UnormSrgb,
        Self::Bgra8UnormSrgb,
        Self::Rgba8Unorm,
        Self::Bgra8Unorm,
    ];

    /// Authored enum variant name shown in project settings schemas.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rgba8UnormSrgb => "Rgba8UnormSrgb",
            Self::Bgra8UnormSrgb => "Bgra8UnormSrgb",
            Self::Rgba8Unorm => "Rgba8Unorm",
            Self::Bgra8Unorm => "Bgra8Unorm",
        }
    }

    /// Corresponding GPU texture format.
    #[must_use]
    pub const fn texture_format(self) -> TextureFormat {
        match self {
            Self::Rgba8UnormSrgb => TextureFormat::Rgba8UnormSrgb,
            Self::Bgra8UnormSrgb => TextureFormat::Bgra8UnormSrgb,
            Self::Rgba8Unorm => TextureFormat::Rgba8Unorm,
            Self::Bgra8Unorm => TextureFormat::Bgra8Unorm,
        }
    }
}

/// Supported depth-stencil target formats for project render target settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum DepthRenderTargetFormat {
    #[default]
    Depth32Float = 0,
    Depth24Plus = 1,
    Depth24PlusStencil8 = 2,
}

impl DepthRenderTargetFormat {
    /// Every format variant in project settings ordinal order.
    pub const ALL: [Self; 3] = [Self::Depth32Float, Self::Depth24Plus, Self::Depth24PlusStencil8];

    /// Authored enum variant name shown in project settings schemas.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Depth32Float => "Depth32Float",
            Self::Depth24Plus => "Depth24Plus",
            Self::Depth24PlusStencil8 => "Depth24PlusStencil8",
        }
    }

    /// Corresponding GPU texture format.
    #[must_use]
    pub const fn texture_format(self) -> TextureFormat {
        match self {
            Self::Depth32Float => TextureFormat::Depth32Float,
            Self::Depth24Plus => TextureFormat::Depth24Plus,
            Self::Depth24PlusStencil8 => TextureFormat::Depth24PlusStencil8,
        }
    }
}

/// Compiled render target settings owned by the project render pipeline.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct RenderTargetConfig {
    #[serde(default)]
    pub render_scale: Option<f32>,
    #[serde(default)]
    pub hdr_format: Option<HdrRenderTargetFormat>,
    #[serde(default)]
    pub ldr_format: Option<LdrRenderTargetFormat>,
    #[serde(default)]
    pub depth_format: Option<DepthRenderTargetFormat>,
    #[serde(default)]
    pub sample_count: Option<u32>,
}

/// Configuration for a single feature in the compiled pipeline.
///
/// `id` is the engine feature id (`AcaciaRenderFeature::id`). The on-disk key is `id`;
/// the managed `ToPipelineConfigPayload` emits `["id"] = feature.Id.Value` to
/// match. `event` and `order` place the feature, each defaulting to the
/// feature's own; the event is saved by name.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct AcaciaRenderFeatureConfig {
    pub id: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub settings: acacia_binary::Table,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<crate::RenderPassEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
}

fn default_enabled() -> bool {
    true
}

impl AcaciaRendererConfig {
    /// Decode a baked binary-value pipeline configuration.
    pub fn from_binary(bytes: &[u8]) -> Result<Self, RenderConfigError> {
        let value = acacia_binary::binary_value::decode(bytes)?;
        Ok(acacia_binary::from_value(value)?)
    }

    /// Encode this pipeline configuration to a baked binary-value payload.
    #[cfg(any(feature = "authoring", test))]
    pub fn to_binary(&self) -> Result<Vec<u8>, RenderConfigError> {
        let value = acacia_binary::to_value(self)?;
        Ok(acacia_binary::binary_value::encode(&value)?)
    }

    /// Parse a `AcaciaRendererConfig` from a TOML string.
    #[cfg(any(feature = "authoring", test))]
    pub fn from_toml(toml_str: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(toml_str)
    }

    /// Serialize to a TOML string.
    #[cfg(any(feature = "authoring", test))]
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }
}

#[cfg(test)]
#[path = "tests/config/mod.rs"]
mod tests;
