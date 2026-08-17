use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

mod catalog;
mod compiler;
mod merge;
mod registry;
pub mod settings;
mod validation;

pub use catalog::{
    authored_feature_catalog, authored_feature_descriptor, authored_feature_required_package,
    AuthoredFeatureDescriptor, AuthoredFeatureDomain, RendererContext,
};
pub use compiler::compile_authored_renderer;
pub(crate) use compiler::{renderer_integer, renderer_number};
pub use merge::merge_pipeline_config_into;
pub use registry::{apply_authored_pipeline, RenderFeatureConstructorRegistry};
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
    /// Authored 3D rendering path (0=Forward, 1=ForwardPlus, 2=Deferred). Only
    /// consumed for `AcaciaRendererAsset3D` by the additive startup merge, which
    /// validates it against the plugin-assembled baseline shape. The 2D renderer
    /// is identified by `type = "AcaciaRendererAsset2D"` instead of a path value.
    #[serde(default)]
    pub rendering_path: Option<i64>,
    #[serde(default)]
    pub y_sort_scale: Option<f32>,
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
        Ok(acacia_binary::binary_value::encode(&value))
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
mod tests {
    use super::*;

    #[test]
    fn pipeline_config_roundtrip() {
        let config = PipelineConfig {
            asset_type: Some("AcaciaRendererAsset3D".into()),
            rendering_path: None,
            y_sort_scale: None,
            isometric_angle: None,
            features: vec![
                FeatureConfig {
                    id: "acacia::gbuffer".into(),
                    enabled: true,
                    settings: acacia_binary::Table::new(),
                },
                FeatureConfig {
                    id: "acacia::tonemap".into(),
                    enabled: false,
                    settings: acacia_binary::Table::new(),
                },
            ],
        };
        let toml_str = config.to_toml().unwrap();
        let parsed = PipelineConfig::from_toml(&toml_str).unwrap();
        assert_eq!(parsed.features.len(), 2);
        assert_eq!(parsed.features[0].id, "acacia::gbuffer");
        assert!(parsed.features[0].enabled);
        assert_eq!(parsed.features[1].id, "acacia::tonemap");
        assert!(!parsed.features[1].enabled);
    }

    #[test]
    fn pipeline_config_binary_roundtrip() {
        let config = PipelineConfig {
            asset_type: Some("AcaciaRendererAsset2D".into()),
            rendering_path: None,
            y_sort_scale: Some(100.0),
            isometric_angle: Some(30.0),
            features: vec![FeatureConfig {
                id: "acacia::render2d".into(),
                enabled: true,
                settings: acacia_binary::Table::new(),
            }],
        };
        let bytes = config.to_binary().unwrap();
        let parsed = PipelineConfig::from_binary(&bytes).unwrap();
        assert_eq!(parsed.asset_type.as_deref(), Some("AcaciaRendererAsset2D"));
        assert_eq!(parsed.y_sort_scale, Some(100.0));
        assert_eq!(parsed.isometric_angle, Some(30.0));
        assert_eq!(parsed.features.len(), 1);
        assert_eq!(parsed.features[0].id, "acacia::render2d");
    }

    #[test]
    fn pipeline_config_from_toml_string() {
        let toml_str = r#"
type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;
        let config = PipelineConfig::from_toml(toml_str).unwrap();
        assert_eq!(config.asset_type.as_deref(), Some("AcaciaRendererAsset3D"));
        assert_eq!(config.features.len(), 2);
        assert_eq!(config.features[0].id, "acacia::opaque_unlit");
    }
}
