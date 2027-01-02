use acacia_core::{SettingBlend, SettingField, SettingRange, SettingSchema, SettingValue, SettingValueKind};

use super::*;
use crate::config::{FeatureSettingError, RenderFeatureDescriptor, authored_rendering_path};

fn table(source: &str) -> Table {
    toml::from_str(source).unwrap()
}

fn field(name: &str, kind: SettingValueKind, default: SettingValue, range: Option<SettingRange>) -> SettingField {
    let blend = if kind == SettingValueKind::F32 {
        SettingBlend::Lerp
    } else {
        SettingBlend::Step
    };
    SettingField::new(
        name.to_owned(),
        kind,
        default,
        blend,
        name.to_owned(),
        String::new(),
        range,
        Vec::new(),
        None,
        None,
        Vec::new(),
    )
    .unwrap()
}

fn range(min: Option<f64>, max: Option<f64>) -> Option<SettingRange> {
    Some(SettingRange::new(min, max).unwrap())
}

/// The registry the packages of a full game would fill, with the features
/// these tests author, as stand-ins that construct nothing.
fn registry() -> RenderFeatureConstructorRegistry {
    const BOTH: &[CameraSourceKind] = &[CameraSourceKind::Camera3D, CameraSourceKind::Camera2D];
    const ONLY_3D: &[CameraSourceKind] = &[CameraSourceKind::Camera3D];
    const ONLY_2D: &[CameraSourceKind] = &[CameraSourceKind::Camera2D];
    let mut registry = RenderFeatureConstructorRegistry::new();
    for (id, asset_type, kinds) in [
        ("acacia::sprites", "acacia.render2d.spritesfeature", ONLY_2D),
        ("acacia::gbuffer", "acacia.render3d.gbufferfeature", ONLY_3D),
        ("acacia::opaque", "acacia.render3d.opaquefeature", ONLY_3D),
        ("acacia::sky", "acacia.render3d.skyfeature", ONLY_3D),
        ("acacia::transparent", "acacia.render3d.transparentfeature", ONLY_3D),
        ("acacia::world_sprites", "acacia.render2d.worldspritesfeature", ONLY_3D),
        ("acacia::color_grading", "acacia.post.colorgradingfeature", BOTH),
        ("acacia::tonemap", "acacia.post.tonemapfeature", BOTH),
        ("acacia::ui_world_space", "acacia.uipaint.uiworldspacefeature", BOTH),
        ("acacia::ui_screen_camera", "acacia.uipaint.uiscreencamerafeature", BOTH),
        ("acacia::anti_aliasing", "acacia.post.antialiasingfeature", BOTH),
        ("acacia::composite", "acacia.post.compositefeature", BOTH),
        ("acacia::ui_overlay", "acacia.uipaint.uioverlayfeature", BOTH),
    ] {
        registry.register(RenderFeatureDescriptor::new(id, asset_type).with_kinds(kinds), |_| {
            Err("compiling constructs nothing".into())
        });
    }
    let bloom = SettingSchema::new(
        "acacia::bloom".to_owned(),
        vec![
            field(
                "threshold",
                SettingValueKind::F32,
                SettingValue::F32(1.0),
                range(Some(0.0), None),
            ),
            field(
                "scatter",
                SettingValueKind::F32,
                SettingValue::F32(0.7),
                range(Some(0.0), Some(1.0)),
            ),
            field(
                "max_iterations",
                SettingValueKind::U32,
                SettingValue::U32(6),
                range(Some(1.0), None),
            ),
        ],
    )
    .unwrap();
    registry.register(
        RenderFeatureDescriptor::new("acacia::bloom", "acacia.post.bloomfeature").with_settings(bloom),
        |_| Err("compiling constructs nothing".into()),
    );
    let sort = SettingSchema::new(
        "renderer2d".to_owned(),
        vec![field(
            "isometric_angle",
            SettingValueKind::F32,
            SettingValue::F32(45.0),
            range(Some(0.0), Some(90.0)),
        )],
    )
    .unwrap();
    registry.register_renderer_settings(CameraSourceKind::Camera2D, sort);
    registry
}

fn isometric_angle(config: &AcaciaRendererConfig) -> Option<f64> {
    config.settings.get("isometric_angle").and_then(Value::as_float)
}

#[test]
fn compiles_resolved_2d_features_in_authored_order() {
    let renderer = table(
        r#"
type = "acacia.render.renderer2d"
feature_assets = ["render", "overlay"]
"#,
    );
    let config = compile_authored_renderer(&renderer, &registry(), |reference| match reference {
        "render" => Ok(table("type = \"acacia.render2d.spritesfeature\"")),
        "overlay" => Ok(table("type = \"acacia.uipaint.uioverlayfeature\"")),
        _ => unreachable!(),
    })
    .unwrap();

    assert_eq!(config.asset_type.as_deref(), Some("acacia.render.renderer2d"));
    assert_eq!(isometric_angle(&config), Some(45.0));
    assert_eq!(config.features[0].id, "acacia::sprites");
    assert_eq!(config.features[1].id, "acacia::ui_overlay");
}

#[test]
fn rejects_unknown_and_cross_dimension_features() {
    let renderer = table(
        r#"
type = "acacia.render.renderer2d"
feature_assets = ["feature"]
"#,
    );
    let error = compile_authored_renderer(&renderer, &registry(), |_| {
        Ok(table("type = \"acacia.render3d.gbufferfeature\""))
    })
    .unwrap_err();
    assert!(matches!(
        error,
        RenderConfigError::IncompatibleFeatureDomain {
            renderer: "acacia.render.renderer2d",
            ..
        }
    ));

    let error =
        compile_authored_renderer(&renderer, &registry(), |_| Ok(table("type = \"MysteryFeature\""))).unwrap_err();
    assert!(matches!(error, RenderConfigError::UnknownFeatureAssetType { .. }));
}

#[test]
fn rejects_rendering_path_on_2d_renderer() {
    let renderer = table(
        r#"
type = "acacia.render.renderer2d"
rendering_path = 2
"#,
    );
    let error = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap_err();

    assert!(matches!(
        error,
        RenderConfigError::RendererFieldWrongType {
            renderer: "acacia.render.renderer3d",
            ..
        }
    ));
}

#[test]
fn compiles_2d_renderer_without_rendering_path() {
    let renderer = table(
        r#"
type = "acacia.render.renderer2d"
"#,
    );
    let config = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap();

    assert_eq!(config.rendering_path, None);
    assert_eq!(isometric_angle(&config), Some(45.0));
}

#[test]
fn compiles_2d_renderer_with_sort_settings() {
    let renderer = table(
        r#"
type = "acacia.render.renderer2d"
isometric_angle = 30.0
"#,
    );
    let config = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap();

    assert_eq!(isometric_angle(&config), Some(30.0));
}

#[test]
fn compiles_3d_renderer_with_rendering_path() {
    let renderer = table(
        r#"
type = "acacia.render.renderer3d"
rendering_path = 1
"#,
    );
    let config = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap();

    assert_eq!(config.rendering_path, Some(1));
    assert!(config.settings.is_empty());
}

#[test]
fn compiles_3d_renderer_without_rendering_path_to_deferred() {
    let renderer = table(
        r#"
type = "acacia.render.renderer3d"
"#,
    );
    let config = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap();

    assert_eq!(config.rendering_path, Some(0));
}

#[test]
fn rejects_2d_sort_field_on_3d_renderer() {
    let renderer = table(
        r#"
type = "acacia.render.renderer3d"
isometric_angle = 30.0
"#,
    );
    let error = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap_err();

    assert!(
        matches!(
            error,
            RenderConfigError::RendererFieldWrongType {
                ref field,
                renderer: "acacia.render.renderer2d",
            } if field == "isometric_angle"
        ),
        "{error}"
    );
}

#[test]
fn rejects_invalid_2d_sort_settings_with_exact_errors() {
    for value in [
        Value::Float(-1.0),
        Value::Float(90.5),
        Value::Float(f64::INFINITY),
        Value::String("steep".to_owned()),
    ] {
        let mut renderer = table("type = \"acacia.render.renderer2d\"");
        renderer.insert("isometric_angle".to_string(), value);

        let error = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap_err();

        assert!(
            matches!(
                &error,
                RenderConfigError::InvalidRendererSettings {
                    source: FeatureSettingError::InvalidValue { key, .. },
                } if key == "isometric_angle"
            ),
            "{error}"
        );
    }
}

#[test]
fn rejects_unknown_renderer_field_for_both_dimensions() {
    for asset_type in ["acacia.render.renderer2d", "acacia.render.renderer3d"] {
        let renderer = table(&format!("type = \"{asset_type}\"\nmystery = true"));
        let error = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap_err();

        assert!(
            matches!(error, RenderConfigError::UnknownRendererField { ref field } if field == "mystery"),
            "{error}"
        );
    }
}

#[test]
fn rejects_render_target_field_on_renderer_asset() {
    let renderer = table(
        r#"
type = "acacia.render.renderer3d"
sample_count = 4
"#,
    );
    let error = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap_err();

    assert!(
        matches!(error, RenderConfigError::UnknownRendererField { ref field } if field == "sample_count"),
        "{error}"
    );
}

#[test]
fn applies_schema_defaults_and_rejects_invalid_settings() {
    let renderer = table(
        r#"
type = "acacia.render.renderer3d"
feature_assets = ["bloom"]
"#,
    );
    let config = compile_authored_renderer(&renderer, &registry(), |_| {
        Ok(table("type = \"acacia.post.bloomfeature\""))
    })
    .unwrap();
    assert_eq!(
        config.features[0]
            .settings
            .get("max_iterations")
            .and_then(Value::as_integer),
        Some(6)
    );

    let error = compile_authored_renderer(&renderer, &registry(), |_| {
        Ok(table("type = \"acacia.post.bloomfeature\"\nscatter = 2.0"))
    })
    .unwrap_err();
    assert!(
        matches!(
            error,
            RenderConfigError::InvalidFeatureSettings {
                ref reference,
                source: FeatureSettingError::InvalidValue { ref key, .. },
            } if reference == "bloom" && key == "scatter"
        ),
        "{error}"
    );
}

fn try_compile_naming_each(
    asset_type: &str,
    feature_types: &[&str],
) -> Result<AcaciaRendererConfig, RenderConfigError> {
    let references = (0..feature_types.len())
        .map(|index| format!("\"feature{index}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let renderer = table(&format!("type = \"{asset_type}\"\nfeature_assets = [{references}]"));
    compile_authored_renderer(&renderer, &registry(), |reference| {
        let index: usize = reference.trim_start_matches("feature").parse().unwrap();
        Ok(table(&format!("type = \"{}\"", feature_types[index])))
    })
}

fn compile_naming_each(asset_type: &str, feature_types: &[&str]) -> AcaciaRendererConfig {
    try_compile_naming_each(asset_type, feature_types).unwrap()
}

fn enabled_ids(config: &AcaciaRendererConfig) -> Vec<&str> {
    config
        .features
        .iter()
        .filter(|feature| feature.enabled)
        .map(|feature| feature.id.as_str())
        .collect()
}

#[test]
fn renderer_naming_each_2d_feature_compiles_to_the_pinned_pipeline() {
    let config = compile_naming_each(
        "acacia.render.renderer2d",
        &[
            "acacia.render2d.spritesfeature",
            "acacia.post.bloomfeature",
            "acacia.post.colorgradingfeature",
            "acacia.post.tonemapfeature",
            "acacia.uipaint.uiworldspacefeature",
            "acacia.uipaint.uiscreencamerafeature",
            "acacia.post.antialiasingfeature",
            "acacia.post.compositefeature",
            "acacia.uipaint.uioverlayfeature",
        ],
    );

    assert_eq!(
        enabled_ids(&config),
        [
            "acacia::sprites",
            "acacia::bloom",
            "acacia::color_grading",
            "acacia::tonemap",
            "acacia::ui_world_space",
            "acacia::ui_screen_camera",
            "acacia::anti_aliasing",
            "acacia::composite",
            "acacia::ui_overlay",
        ]
    );
    assert!(config.features[0].settings.is_empty());
}

#[test]
fn renderer_naming_each_3d_pass_with_world_sprites_compiles_to_the_pinned_pipeline() {
    let config = compile_naming_each(
        "acacia.render.renderer3d",
        &[
            "acacia.render3d.opaquefeature",
            "acacia.render3d.skyfeature",
            "acacia.render3d.transparentfeature",
            "acacia.render2d.worldspritesfeature",
            "acacia.post.tonemapfeature",
            "acacia.post.compositefeature",
        ],
    );

    assert_eq!(
        enabled_ids(&config),
        [
            "acacia::opaque",
            "acacia::sky",
            "acacia::transparent",
            "acacia::world_sprites",
            "acacia::tonemap",
            "acacia::composite",
        ]
    );
}

#[test]
fn a_renderer_compiles_whatever_order_it_lists_its_features_in() {
    // Each feature draws at its event and order, so the list places nothing.
    let features = [
        "acacia.post.tonemapfeature",
        "acacia.render2d.worldspritesfeature",
        "acacia.render3d.opaquefeature",
    ];
    let config = compile_naming_each("acacia.render.renderer3d", &features);
    assert_eq!(
        enabled_ids(&config),
        ["acacia::tonemap", "acacia::world_sprites", "acacia::opaque"]
    );
}

#[test]
fn a_2d_renderer_refuses_world_sprites() {
    let error = try_compile_naming_each(
        "acacia.render.renderer2d",
        &["acacia.render2d.spritesfeature", "acacia.render2d.worldspritesfeature"],
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            RenderConfigError::IncompatibleFeatureDomain {
                ref authored_type,
                renderer: "acacia.render.renderer2d",
                ..
            } if authored_type == "acacia.render2d.worldspritesfeature"
        ),
        "{error}"
    );
}

/// The renderer compiled from one bloom feature asset with `fields`.
fn compile_bloom(fields: &str) -> Result<AcaciaRendererConfig, RenderConfigError> {
    let renderer = table(
        r#"
type = "acacia.render.renderer3d"
feature_assets = ["bloom"]
"#,
    );
    compile_authored_renderer(&renderer, &registry(), |_| {
        Ok(table(&format!("type = \"acacia.post.bloomfeature\"\n{fields}")))
    })
}

#[test]
fn a_feature_asset_places_its_feature_at_the_event_and_order_it_names() {
    let config = compile_bloom("event = \"AfterOpaques\"\norder = -150").unwrap();
    assert_eq!(config.features[0].event, Some(RenderPassEvent::AfterOpaques));
    assert_eq!(config.features[0].order, Some(-150));

    let config = compile_bloom("order = 1").unwrap();
    assert_eq!((config.features[0].event, config.features[0].order), (None, Some(1)));

    let config = compile_bloom("").unwrap();
    assert_eq!((config.features[0].event, config.features[0].order), (None, None));
}

#[test]
fn an_unknown_event_name_in_a_feature_asset_is_a_typed_error() {
    for name in ["AfterEverything", "after_opaques", "afteropaques"] {
        let error = compile_bloom(&format!("event = \"{name}\"")).unwrap_err();
        assert!(
            matches!(
                &error,
                RenderConfigError::UnknownRenderPassEvent { reference, name: named }
                    if reference == "bloom" && named == name
            ),
            "{error}"
        );
    }
}

#[test]
fn an_event_must_be_a_name_and_an_order_a_32_bit_integer() {
    for fields in ["event = 3", "event = \"\"", "event = \" \""] {
        let error = compile_bloom(fields).unwrap_err();
        assert!(
            matches!(error, RenderConfigError::ExpectedNonEmptyStringField { key: "event" }),
            "{fields}: {error}"
        );
    }
    for fields in [
        "order = \"first\"",
        "order = 1.5",
        "order = 2147483648",
        "order = -2147483649",
    ] {
        let error = compile_bloom(fields).unwrap_err();
        assert!(
            matches!(error, RenderConfigError::ExpectedIntegerField { key: "order" }),
            "{fields}: {error}"
        );
    }
    for (fields, order) in [("order = 2147483647", i32::MAX), ("order = -2147483648", i32::MIN)] {
        assert_eq!(
            compile_bloom(fields).unwrap().features[0].order,
            Some(order),
            "{fields}"
        );
    }
}

#[test]
fn every_rendering_path_round_trips_through_its_authored_value() {
    for (value, path) in [
        (0, RenderingPath::Deferred),
        (1, RenderingPath::Forward),
        (2, RenderingPath::ForwardPlus),
    ] {
        let renderer = table(&format!(
            "type = \"acacia.render.renderer3d\"\nrendering_path = {value}\n"
        ));
        let config = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap();
        assert_eq!(authored_rendering_path(&config).unwrap(), Some(path));
        assert_eq!(crate::engine::rendering_path_authored(path), value);
    }
}

#[test]
fn an_unknown_rendering_path_value_is_a_typed_error() {
    let renderer = table("type = \"acacia.render.renderer3d\"\nrendering_path = 3\n");
    let error = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap_err();
    assert!(matches!(error, RenderConfigError::InvalidCompilerRenderingPath));

    let config = AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer3d".into()),
        rendering_path: Some(3),
        settings: Table::new(),
        features: Vec::new(),
        drawn_pass_tags: Vec::new(),
    };
    assert!(matches!(
        authored_rendering_path(&config),
        Err(RenderConfigError::InvalidRenderingPath { value: 3 })
    ));
}

#[test]
fn an_unknown_renderer_asset_type_is_a_typed_error() {
    for authored in [
        "AcaciaRendererXRAsset",
        "AcaciaRenderer3DAsset",
        "Game.acacia.render.renderer3d",
    ] {
        let renderer = table(&format!("type = \"{authored}\"\n"));
        let error = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap_err();
        let RenderConfigError::UnsupportedRendererAssetType { asset_type } = error else {
            panic!("expected an unsupported asset type, got {error:?}");
        };
        assert_eq!(asset_type, authored);
    }
}

#[test]
fn a_feature_registered_only_through_its_descriptor_compiles_with_its_settings() {
    let mut registry = registry();
    let outline = SettingSchema::new(
        "game::outline".to_owned(),
        vec![field(
            "width",
            SettingValueKind::F32,
            SettingValue::F32(2.0),
            range(Some(0.0), Some(8.0)),
        )],
    )
    .unwrap();
    registry.register(
        RenderFeatureDescriptor::new("game::outline", "OutlineFeatureAsset")
            .with_kinds(&[CameraSourceKind::Camera2D])
            .with_settings(outline),
        |_| Err("compiling constructs nothing".into()),
    );
    let renderer = table("type = \"acacia.render.renderer2d\"\nfeature_assets = [\"outline\"]");
    let compile = |asset: &'static str| compile_authored_renderer(&renderer, &registry, |_| Ok(table(asset)));

    let config = compile("type = \"Game.OutlineFeatureAsset\"\nenabled = false").unwrap();
    assert_eq!(config.features[0].id, "game::outline");
    assert!(!config.features[0].enabled);
    assert_eq!(
        config.features[0].settings.get("width").and_then(Value::as_float),
        Some(2.0)
    );
    let config = compile("type = \"OutlineFeatureAsset\"\nwidth = 4").unwrap();
    assert_eq!(
        config.features[0].settings.get("width").and_then(Value::as_float),
        Some(4.0)
    );

    let error = compile("type = \"OutlineFeatureAsset\"\ncolor = 3").unwrap_err();
    assert!(
        matches!(
            &error,
            RenderConfigError::InvalidFeatureSettings {
                source: FeatureSettingError::UnknownSetting { schema, key },
                ..
            } if schema == "game::outline" && key == "color"
        ),
        "{error}"
    );
    let error = compile_authored_renderer(
        &table("type = \"acacia.render.renderer3d\"\nfeature_assets = [\"outline\"]"),
        &registry,
        |_| Ok(table("type = \"OutlineFeatureAsset\"")),
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            RenderConfigError::IncompatibleFeatureDomain {
                renderer: "acacia.render.renderer3d",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn a_renderer_without_its_kinds_settings_schema_takes_no_renderer_settings() {
    let renderer = table("type = \"acacia.render.renderer2d\"\nisometric_angle = 30.0");
    let error =
        compile_authored_renderer(&renderer, &RenderFeatureConstructorRegistry::new(), |_| unreachable!()).unwrap_err();
    assert!(
        matches!(error, RenderConfigError::UnknownRendererField { ref field } if field == "isometric_angle"),
        "{error}"
    );

    let config = compile_authored_renderer(
        &table("type = \"acacia.render.renderer2d\""),
        &RenderFeatureConstructorRegistry::new(),
        |_| unreachable!(),
    )
    .unwrap();
    assert!(config.settings.is_empty());
}

#[test]
fn compiles_and_deduplicates_drawn_pass_tags_for_both_dimensions() {
    for asset_type in ["acacia.render.renderer2d", "acacia.render.renderer3d"] {
        let renderer = table(&format!(
            "type = \"{asset_type}\"\ndrawn_pass_tags = [\"outline\", \"  cel  \", \"outline\"]\n"
        ));
        let config = compile_authored_renderer(&renderer, &registry(), |_| unreachable!()).unwrap();
        assert_eq!(
            config.drawn_pass_tags,
            vec![
                crate::material::MaterialPassTag::new("outline"),
                crate::material::MaterialPassTag::new("cel"),
            ]
        );
    }
}

#[test]
fn rejects_invalid_drawn_pass_tags_fields_and_values() {
    let not_array = table("type = \"acacia.render.renderer3d\"\ndrawn_pass_tags = \"outline\"\n");
    assert!(matches!(
        compile_authored_renderer(&not_array, &registry(), |_| unreachable!()).unwrap_err(),
        RenderConfigError::InvalidDrawnPassTagsField
    ));

    let non_string = table("type = \"acacia.render.renderer3d\"\ndrawn_pass_tags = [123]\n");
    assert!(matches!(
        compile_authored_renderer(&non_string, &registry(), |_| unreachable!()).unwrap_err(),
        RenderConfigError::InvalidDrawnPassTag { index: 0 }
    ));

    let blank = table("type = \"acacia.render.renderer3d\"\ndrawn_pass_tags = [\"outline\", \"  \"]\n");
    assert!(matches!(
        compile_authored_renderer(&blank, &registry(), |_| unreachable!()).unwrap_err(),
        RenderConfigError::EmptyDrawnPassTag { index: 1 }
    ));
}
