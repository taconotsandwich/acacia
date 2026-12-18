use super::*;
use crate::config::authored_rendering_path;

fn table(source: &str) -> Table {
    toml::from_str(source).unwrap()
}

#[test]
fn compiles_resolved_2d_features_in_authored_order() {
    let renderer = table(
        r#"
type = "AcaciaRenderer2DAsset"
feature_assets = ["render", "overlay"]
"#,
    );
    let config = compile_authored_renderer(&renderer, |reference| match reference {
        "render" => Ok(table("type = \"AcaciaSpritesFeatureAsset\"")),
        "overlay" => Ok(table("type = \"AcaciaUIOverlayFeatureAsset\"")),
        _ => unreachable!(),
    })
    .unwrap();

    assert_eq!(config.asset_type.as_deref(), Some("AcaciaRenderer2DAsset"));
    assert_eq!(config.isometric_angle, Some(45.0));
    assert_eq!(config.features[0].id, "acacia::sprites");
    assert_eq!(config.features[1].id, "acacia::ui_overlay");
}

#[test]
fn rejects_unknown_and_cross_dimension_features() {
    let renderer = table(
        r#"
type = "AcaciaRenderer2DAsset"
feature_assets = ["feature"]
"#,
    );
    let error =
        compile_authored_renderer(&renderer, |_| Ok(table("type = \"AcaciaGBufferFeatureAsset\""))).unwrap_err();
    assert!(matches!(
        error,
        RenderConfigError::IncompatibleFeatureDomain {
            renderer: "AcaciaRenderer2DAsset",
            ..
        }
    ));

    let error = compile_authored_renderer(&renderer, |_| Ok(table("type = \"MysteryFeature\""))).unwrap_err();
    assert!(matches!(error, RenderConfigError::UnknownFeatureAssetType { .. }));
}

#[test]
fn rejects_rendering_path_on_2d_renderer() {
    let renderer = table(
        r#"
type = "AcaciaRenderer2DAsset"
rendering_path = 2
"#,
    );
    let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

    assert!(matches!(
        error,
        RenderConfigError::RendererFieldWrongType {
            renderer: "AcaciaRenderer3DAsset",
            ..
        }
    ));
}

#[test]
fn compiles_2d_renderer_without_rendering_path() {
    let renderer = table(
        r#"
type = "AcaciaRenderer2DAsset"
"#,
    );
    let config = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap();

    assert_eq!(config.rendering_path, None);
    assert_eq!(config.isometric_angle, Some(45.0));
}

#[test]
fn compiles_2d_renderer_with_sort_settings() {
    let renderer = table(
        r#"
type = "AcaciaRenderer2DAsset"
isometric_angle = 30.0
"#,
    );
    let config = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap();

    assert_eq!(config.isometric_angle, Some(30.0));
}

#[test]
fn compiles_3d_renderer_with_rendering_path() {
    let renderer = table(
        r#"
type = "AcaciaRenderer3DAsset"
rendering_path = 2
"#,
    );
    let config = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap();

    assert_eq!(config.rendering_path, Some(2));
    assert_eq!(config.isometric_angle, None);
}

#[test]
fn compiles_3d_renderer_without_rendering_path_to_deferred() {
    let renderer = table(
        r#"
type = "AcaciaRenderer3DAsset"
"#,
    );
    let config = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap();

    assert_eq!(config.rendering_path, Some(2));
}

#[test]
fn rejects_2d_sort_field_on_3d_renderer() {
    let renderer = table(
        r#"
type = "AcaciaRenderer3DAsset"
isometric_angle = 30.0
"#,
    );
    let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

    assert!(
        matches!(
            error,
            RenderConfigError::RendererFieldWrongType {
                ref field,
                renderer: "AcaciaRenderer2DAsset",
            } if field == "isometric_angle"
        ),
        "{error}"
    );
}

#[test]
fn rejects_invalid_2d_sort_settings_with_exact_errors() {
    for (field, value, expected_angle) in [
        ("isometric_angle", Value::Float(-1.0), -1.0_f32),
        ("isometric_angle", Value::Float(f64::INFINITY), f32::INFINITY),
    ] {
        let mut renderer = table("type = \"AcaciaRenderer2DAsset\"");
        renderer.insert(field.to_string(), value);

        let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

        assert!(
            matches!(error, RenderConfigError::InvalidIsometricAngle { angle } if angle == expected_angle),
            "{error}"
        );
    }
}

#[test]
fn rejects_unknown_renderer_field_for_both_dimensions() {
    for asset_type in ["AcaciaRenderer2DAsset", "AcaciaRenderer3DAsset"] {
        let renderer = table(&format!("type = \"{asset_type}\"\nmystery = true"));
        let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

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
type = "AcaciaRenderer3DAsset"
sample_count = 4
"#,
    );
    let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

    assert!(
        matches!(error, RenderConfigError::UnknownRendererField { ref field } if field == "sample_count"),
        "{error}"
    );
}

#[test]
fn applies_catalog_defaults_and_rejects_invalid_settings() {
    let renderer = table(
        r#"
type = "AcaciaRenderer3DAsset"
feature_assets = ["bloom"]
"#,
    );
    let config = compile_authored_renderer(&renderer, |_| Ok(table("type = \"AcaciaBloomFeatureAsset\""))).unwrap();
    assert_eq!(
        config.features[0]
            .settings
            .get("max_iterations")
            .and_then(Value::as_integer),
        Some(6)
    );

    let error = compile_authored_renderer(&renderer, |_| {
        Ok(table("type = \"AcaciaBloomFeatureAsset\"\nscatter = 2.0"))
    })
    .unwrap_err();
    assert!(
        matches!(
            error,
            RenderConfigError::InvalidFeatureSettings {
                ref reference,
                source: crate::config::FeatureSettingsError::OutOfF32Range {
                    key: "scatter",
                    min,
                    max,
                },
            } if reference == "bloom" && min == 0.0 && max == 1.0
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
    compile_authored_renderer(&renderer, |reference| {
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
        "AcaciaRenderer2DAsset",
        &[
            "AcaciaSpritesFeatureAsset",
            "AcaciaBloomFeatureAsset",
            "AcaciaColorGradingFeatureAsset",
            "AcaciaTonemapFeatureAsset",
            "AcaciaUIWorldSpaceFeatureAsset",
            "AcaciaUIScreenCameraFeatureAsset",
            "AcaciaAntiAliasingFeatureAsset",
            "AcaciaCompositeFeatureAsset",
            "AcaciaUIOverlayFeatureAsset",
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
        "AcaciaRenderer3DAsset",
        &[
            "AcaciaOpaqueFeatureAsset",
            "AcaciaSkyFeatureAsset",
            "AcaciaTransparentFeatureAsset",
            "AcaciaWorldSpritesFeatureAsset",
            "AcaciaTonemapFeatureAsset",
            "AcaciaCompositeFeatureAsset",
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
fn world_sprites_draw_after_the_opaque_pass_and_before_the_tone_map() {
    for (features, before, after) in [
        (
            [
                "AcaciaWorldSpritesFeatureAsset",
                "AcaciaOpaqueFeatureAsset",
                "AcaciaTonemapFeatureAsset",
            ],
            "acacia::opaque",
            "acacia::world_sprites",
        ),
        (
            [
                "AcaciaOpaqueFeatureAsset",
                "AcaciaTonemapFeatureAsset",
                "AcaciaWorldSpritesFeatureAsset",
            ],
            "acacia::world_sprites",
            "acacia::tonemap",
        ),
    ] {
        let error = try_compile_naming_each("AcaciaRenderer3DAsset", &features).unwrap_err();
        assert!(
            matches!(
                error,
                RenderConfigError::FeatureOrderViolation {
                    before: actual_before,
                    after: actual_after,
                } if actual_before == before && actual_after == after
            ),
            "{error}"
        );
    }
}

#[test]
fn a_2d_renderer_refuses_world_sprites() {
    let error = try_compile_naming_each(
        "AcaciaRenderer2DAsset",
        &["AcaciaSpritesFeatureAsset", "AcaciaWorldSpritesFeatureAsset"],
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            RenderConfigError::IncompatibleFeatureDomain {
                ref authored_type,
                renderer: "AcaciaRenderer2DAsset",
                ..
            } if authored_type == "AcaciaWorldSpritesFeatureAsset"
        ),
        "{error}"
    );
}

/// The renderer compiled from one bloom feature asset with `fields`.
fn compile_bloom(fields: &str) -> Result<AcaciaRendererConfig, RenderConfigError> {
    let renderer = table(
        r#"
type = "AcaciaRenderer3DAsset"
feature_assets = ["bloom"]
"#,
    );
    compile_authored_renderer(&renderer, |_| {
        Ok(table(&format!("type = \"AcaciaBloomFeatureAsset\"\n{fields}")))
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
        (0, RenderingPath::Forward),
        (1, RenderingPath::ForwardPlus),
        (2, RenderingPath::Deferred),
    ] {
        let renderer = table(&format!("type = \"AcaciaRenderer3DAsset\"\nrendering_path = {value}\n"));
        let config = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap();
        assert_eq!(authored_rendering_path(&config).unwrap(), Some(path));
        assert_eq!(path.authored(), value);
    }
}

#[test]
fn an_unknown_rendering_path_value_is_a_typed_error() {
    let renderer = table("type = \"AcaciaRenderer3DAsset\"\nrendering_path = 3\n");
    let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();
    assert!(matches!(error, RenderConfigError::InvalidCompilerRenderingPath));

    let config = AcaciaRendererConfig {
        asset_type: Some("AcaciaRenderer3DAsset".into()),
        rendering_path: Some(3),
        isometric_angle: None,
        features: Vec::new(),
    };
    assert!(matches!(
        authored_rendering_path(&config),
        Err(RenderConfigError::InvalidRenderingPath { value: 3 })
    ));
}

#[test]
fn an_unknown_renderer_asset_type_is_a_typed_error() {
    for asset_type in ["AcaciaRendererXRAsset", "Acacia.Engine.Rendering.AcaciaRendererXRAsset"] {
        let renderer = table(&format!("type = \"{asset_type}\"\n"));
        let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();
        let RenderConfigError::UnsupportedRendererAssetType { asset_type } = error else {
            panic!("expected an unsupported asset type, got {error:?}");
        };
        assert_eq!(asset_type, "AcaciaRendererXRAsset");
    }
}
