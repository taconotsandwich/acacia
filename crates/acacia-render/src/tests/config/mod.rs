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
