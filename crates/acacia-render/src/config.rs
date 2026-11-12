use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

mod catalog;
mod compiler;
mod merge;
#[cfg(feature = "authoring")]
mod project_renderers;
mod registry;
mod rendering_path;
pub mod settings;
mod validation;

pub use catalog::{
    AuthoredFeatureDescriptor, AuthoredFeatureDomain, RendererContext, authored_feature_catalog,
    authored_feature_descriptor, authored_feature_required_package,
};
pub use compiler::compile_authored_renderer;
pub(crate) use compiler::{renderer_integer, renderer_number};
pub use merge::{
    carry_over_features, insert_feature_in_canonical_order, merge_pipeline_config_into,
};
#[cfg(feature = "authoring")]
pub use project_renderers::compile_project_renderers;
pub use registry::{
    RenderFeatureConstructorRegistry, apply_authored_pipeline, compose_camera_renderer,
};
pub use rendering_path::{authored_rendering_path, shape_for_rendering_path};
pub use validation::{
    is_2d_renderer_config, render_target_settings_from_config, validate_authored_pipeline_order,
    validate_renderer_asset_type,
};

/// Deserialized pipeline configuration from a compiled renderer payload.
///
/// This is the engine-facing intermediate representation: the compiler
/// ([`compile_authored_renderer`]) translates authored renderer/feature assets
/// into it, and the managed full-replace path emits the same shape. Features are
/// keyed by their engine `id` (the `RenderFeature::id`, e.g. `acacia::gbuffer`),
/// not by the authored asset type; the catalog performs that translation so the
/// applied config speaks a single vocabulary.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct PipelineConfig {
    #[serde(rename = "type", default)]
    pub asset_type: Option<String>,
    /// Authored 3D rendering path, a [`RenderingPath`](crate::RenderingPath)
    /// value. Only consumed for `AcaciaRendererAsset3D` by the additive startup
    /// merge, which shapes the plugin-assembled pipeline for it. The 2D
    /// renderer is identified by `type = "AcaciaRendererAsset2D"` instead of a
    /// path value.
    #[serde(default)]
    pub rendering_path: Option<i64>,
    #[serde(default)]
    pub isometric_angle: Option<f32>,
    #[serde(default)]
    pub features: Vec<FeatureConfig>,
}

/// Compiled render target settings owned by the project render pipeline.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct RenderTargetConfig {
    #[serde(default)]
    pub render_scale: Option<f32>,
    #[serde(default)]
    pub hdr_format: Option<String>,
    #[serde(default)]
    pub ldr_format: Option<String>,
    #[serde(default)]
    pub depth_format: Option<String>,
    #[serde(default)]
    pub sample_count: Option<u32>,
}

/// Configuration for a single feature in the compiled pipeline.
///
/// `id` is the engine feature id (`RenderFeature::id`). The on-disk key is `id`;
/// the managed `ToPipelineConfigPayload` emits `["id"] = feature.Id.Value` to
/// match.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct FeatureConfig {
    pub id: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub settings: acacia_binary::Table,
}

fn default_enabled() -> bool {
    true
}

impl PipelineConfig {
    /// Decode a baked binary-value pipeline configuration.
    pub fn from_binary(bytes: &[u8]) -> Result<Self, String> {
        let value =
            acacia_binary::binary_value::decode(bytes).map_err(|error| error.to_string())?;
        acacia_binary::from_value(value).map_err(|error| error.to_string())
    }

    /// Encode this pipeline configuration to a baked binary-value payload.
    #[cfg(any(feature = "authoring", test))]
    pub fn to_binary(&self) -> Result<Vec<u8>, String> {
        let value = acacia_binary::to_value(self).map_err(|error| error.to_string())?;
        acacia_binary::binary_value::encode(&value).map_err(|error| error.to_string())
    }

    /// Parse a `PipelineConfig` from a TOML string.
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
