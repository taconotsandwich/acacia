use super::*;
use crate::RenderPassEvent;

#[test]
fn pipeline_config_roundtrip() {
    let config = AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer3d".into()),
        rendering_path: None,
        settings: acacia_binary::Table::new(),
        features: vec![
            AcaciaRenderFeatureConfig {
                id: "acacia::gbuffer".into(),
                enabled: true,
                settings: acacia_binary::Table::new(),
                event: None,
                order: None,
            },
            AcaciaRenderFeatureConfig {
                id: "acacia::tonemap".into(),
                enabled: false,
                settings: acacia_binary::Table::new(),
                event: None,
                order: None,
            },
        ],
        drawn_pass_tags: Vec::new(),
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
        asset_type: Some("acacia.render.renderer2d".into()),
        rendering_path: None,
        settings: acacia_binary::Table::from([("isometric_angle".to_owned(), acacia_binary::Value::Float(30.0))]),
        features: vec![AcaciaRenderFeatureConfig {
            id: "acacia::sprites".into(),
            enabled: true,
            settings: acacia_binary::Table::new(),
            event: None,
            order: None,
        }],
        drawn_pass_tags: Vec::new(),
    };
    let bytes = config.to_binary().unwrap();
    let parsed = AcaciaRendererConfig::from_binary(&bytes).unwrap();
    assert_eq!(parsed.asset_type.as_deref(), Some("acacia.render.renderer2d"));
    assert_eq!(
        parsed
            .settings
            .get("isometric_angle")
            .and_then(acacia_binary::Value::as_float),
        Some(30.0)
    );
    assert_eq!(parsed.features.len(), 1);
    assert_eq!(parsed.features[0].id, "acacia::sprites");
}

#[test]
fn a_renderer_entry_saves_its_event_by_name_and_its_order() {
    let config = AcaciaRendererConfig::from_toml(
        r#"
type = "acacia.render.renderer3d"

[[features]]
id = "acacia::bloom"
event = "AfterOpaques"
order = -150

[[features]]
id = "acacia::tonemap"
"#,
    )
    .unwrap();
    let places = |config: &AcaciaRendererConfig| {
        config
            .features
            .iter()
            .map(|feature| (feature.event, feature.order))
            .collect::<Vec<_>>()
    };
    let expected = [(Some(RenderPassEvent::AfterOpaques), Some(-150)), (None, None)];
    assert_eq!(places(&config), expected);

    let toml = config.to_toml().unwrap();
    assert!(toml.contains("event = \"AfterOpaques\""), "{toml}");
    assert_eq!(places(&AcaciaRendererConfig::from_toml(&toml).unwrap()), expected);
    let baked = AcaciaRendererConfig::from_binary(&config.to_binary().unwrap()).unwrap();
    assert_eq!(places(&baked), expected);
}

#[test]
fn an_unknown_event_name_in_a_baked_renderer_entry_is_a_typed_error() {
    let entry = acacia_binary::Table::from([
        ("id".to_string(), acacia_binary::Value::String("acacia::bloom".into())),
        (
            "event".to_string(),
            acacia_binary::Value::String("AfterEverything".into()),
        ),
    ]);
    let renderer = acacia_binary::Table::from([
        (
            "type".to_string(),
            acacia_binary::Value::String("acacia.render.renderer3d".into()),
        ),
        (
            "features".to_string(),
            acacia_binary::Value::Array(vec![acacia_binary::Value::Table(entry)]),
        ),
    ]);
    let bytes = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(renderer)).unwrap();

    let error = AcaciaRendererConfig::from_binary(&bytes).unwrap_err();

    assert!(matches!(error, RenderConfigError::Value(_)), "{error}");
    assert!(error.to_string().contains("AfterEverything"), "{error}");
}

#[test]
fn pipeline_config_from_toml_string() {
    let toml_str = r#"
type = "acacia.render.renderer3d"

[[features]]
id = "acacia::opaque"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;
    let config = AcaciaRendererConfig::from_toml(toml_str).unwrap();
    assert_eq!(config.asset_type.as_deref(), Some("acacia.render.renderer3d"));
    assert_eq!(config.features.len(), 2);
    assert_eq!(config.features[0].id, "acacia::opaque");
}
