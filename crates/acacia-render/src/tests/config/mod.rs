use super::*;

#[test]
fn pipeline_config_roundtrip() {
    let config = AcaciaRendererConfig {
        asset_type: Some("AcaciaRenderer3DAsset".into()),
        rendering_path: None,
        isometric_angle: None,
        features: vec![
            AcaciaRenderFeatureConfig {
                id: "acacia::gbuffer".into(),
                enabled: true,
                settings: acacia_binary::Table::new(),
            },
            AcaciaRenderFeatureConfig {
                id: "acacia::tonemap".into(),
                enabled: false,
                settings: acacia_binary::Table::new(),
            },
        ],
    };
    let toml_str = config.to_toml().unwrap();
    let parsed = AcaciaRendererConfig::from_toml(&toml_str).unwrap();
    assert_eq!(parsed.features.len(), 2);
    assert_eq!(parsed.features[0].id, "acacia::gbuffer");
    assert!(parsed.features[0].enabled);
    assert_eq!(parsed.features[1].id, "acacia::tonemap");
    assert!(!parsed.features[1].enabled);
}

#[test]
fn pipeline_config_binary_roundtrip() {
    let config = AcaciaRendererConfig {
        asset_type: Some("AcaciaRenderer2DAsset".into()),
        rendering_path: None,
        isometric_angle: Some(30.0),
        features: vec![AcaciaRenderFeatureConfig {
            id: "acacia::sprites".into(),
            enabled: true,
            settings: acacia_binary::Table::new(),
        }],
    };
    let bytes = config.to_binary().unwrap();
    let parsed = AcaciaRendererConfig::from_binary(&bytes).unwrap();
    assert_eq!(parsed.asset_type.as_deref(), Some("AcaciaRenderer2DAsset"));
    assert_eq!(parsed.isometric_angle, Some(30.0));
    assert_eq!(parsed.features.len(), 1);
    assert_eq!(parsed.features[0].id, "acacia::sprites");
}

#[test]
fn pipeline_config_from_toml_string() {
    let toml_str = r#"
type = "AcaciaRenderer3DAsset"

[[features]]
id = "acacia::opaque"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;
    let config = AcaciaRendererConfig::from_toml(toml_str).unwrap();
    assert_eq!(config.asset_type.as_deref(), Some("AcaciaRenderer3DAsset"));
    assert_eq!(config.features.len(), 2);
    assert_eq!(config.features[0].id, "acacia::opaque");
}
