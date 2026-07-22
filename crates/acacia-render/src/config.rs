use std::collections::HashMap;

use acacia_ecs::Resource;
use serde::{Deserialize, Serialize};

use crate::pipeline::RenderPipeline;

/// Deserialized pipeline configuration from a TOML asset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineConfig {
    #[serde(rename = "type", default)]
    pub asset_type: Option<String>,
    /// Authored 3D rendering path (0=Forward, 1=ForwardPlus, 2=Deferred). Only
    /// consumed for `AcaciaRenderer3DAsset` by the additive startup merge, which
    /// validates it against the plugin-assembled baseline shape. The 2D renderer
    /// is identified by `type = "AcaciaRenderer2DAsset"` instead of a path value.
    #[serde(default)]
    pub rendering_path: Option<i64>,
    #[serde(default)]
    pub render_target: RenderTargetConfig,
    #[serde(default)]
    pub features: Vec<FeatureConfig>,
}

/// Native render target settings serialized by managed renderer assets.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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

/// Configuration for a single feature in the pipeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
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

/// Type alias for feature factory functions.
type FeatureFactory =
    Box<dyn Fn(&acacia_binary::Table) -> Box<dyn crate::feature::RenderFeature> + Send + Sync>;

/// Maps feature IDs to factory functions for deserialization.
pub struct FeatureRegistry {
    factories: HashMap<String, FeatureFactory>,
}

impl Resource for FeatureRegistry {}

impl FeatureRegistry {
    pub fn new() -> Self {
        Self {
            factories: HashMap::new(),
        }
    }

    /// Register a factory function for a feature ID.
    pub fn register<F>(&mut self, id: &str, factory: F)
    where
        F: Fn(&acacia_binary::Table) -> Box<dyn crate::feature::RenderFeature>
            + Send
            + Sync
            + 'static,
    {
        self.factories.insert(id.to_string(), Box::new(factory));
    }

    /// Build a `RenderPipeline` from a `PipelineConfig` using registered factories.
    pub fn build_pipeline(&self, config: &PipelineConfig) -> Result<RenderPipeline, String> {
        let mut pipeline = RenderPipeline::new();
        for feature_config in &config.features {
            let factory = self
                .factories
                .get(&feature_config.id)
                .ok_or_else(|| format!("unknown feature ID: \"{}\"", feature_config.id))?;
            let feature = factory(&feature_config.settings);
            pipeline.add_feature_enabled(feature, feature_config.enabled);
        }
        Ok(pipeline)
    }

    /// Check if a feature ID is registered.
    pub fn has_feature(&self, id: &str) -> bool {
        self.factories.contains_key(id)
    }

    /// Get all registered feature IDs.
    pub fn registered_ids(&self) -> Vec<&str> {
        self.factories.keys().map(|s| s.as_str()).collect()
    }
}

impl Default for FeatureRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::RenderFeature;
    use crate::graph::RenderGraph;
    use acacia_ecs::World;

    struct DummyFeature {
        feature_id: &'static str,
    }

    impl RenderFeature for DummyFeature {
        fn id(&self) -> &'static str {
            self.feature_id
        }
        fn name(&self) -> &str {
            self.feature_id
        }
        fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
    }

    #[test]
    fn pipeline_config_roundtrip() {
        let config = PipelineConfig {
            asset_type: Some("RenderPipelineData".into()),
            rendering_path: None,
            render_target: RenderTargetConfig::default(),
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
    fn feature_registry_build_pipeline() {
        let mut registry = FeatureRegistry::new();
        registry.register("test::a", |_| {
            Box::new(DummyFeature {
                feature_id: "test::a",
            })
        });
        registry.register("test::b", |_| {
            Box::new(DummyFeature {
                feature_id: "test::b",
            })
        });

        let config = PipelineConfig {
            asset_type: None,
            rendering_path: None,
            render_target: RenderTargetConfig::default(),
            features: vec![
                FeatureConfig {
                    id: "test::a".into(),
                    enabled: true,
                    settings: acacia_binary::Table::new(),
                },
                FeatureConfig {
                    id: "test::b".into(),
                    enabled: false,
                    settings: acacia_binary::Table::new(),
                },
            ],
        };

        let pipeline = registry.build_pipeline(&config).unwrap();
        let info = pipeline.feature_info();
        assert_eq!(info.len(), 2);
        assert_eq!(info[0].id, "test::a");
        assert!(info[0].enabled);
        assert_eq!(info[1].id, "test::b");
        assert!(!info[1].enabled);
    }

    #[test]
    fn feature_registry_unknown_id_errors() {
        let registry = FeatureRegistry::new();
        let config = PipelineConfig {
            asset_type: None,
            rendering_path: None,
            render_target: RenderTargetConfig::default(),
            features: vec![FeatureConfig {
                id: "nonexistent".into(),
                enabled: true,
                settings: acacia_binary::Table::new(),
            }],
        };
        let err = registry.build_pipeline(&config).unwrap_err();
        assert!(err.contains("nonexistent"));
    }

    #[test]
    fn feature_registry_has_feature() {
        let mut registry = FeatureRegistry::new();
        registry.register("test::a", |_| {
            Box::new(DummyFeature {
                feature_id: "test::a",
            })
        });
        assert!(registry.has_feature("test::a"));
        assert!(!registry.has_feature("test::b"));
    }

    #[test]
    fn pipeline_config_from_toml_string() {
        let toml_str = r#"
type = "RenderPipelineData"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;
        let config = PipelineConfig::from_toml(toml_str).unwrap();
        assert_eq!(config.asset_type.as_deref(), Some("RenderPipelineData"));
        assert_eq!(config.features.len(), 2);
    }
}
