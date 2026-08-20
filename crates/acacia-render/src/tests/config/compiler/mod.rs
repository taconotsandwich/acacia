use super::*;

fn table(source: &str) -> Table {
    toml::from_str(source).unwrap()
}

#[test]
fn compiles_resolved_2d_features_in_authored_order() {
    let renderer = table(
        r#"
type = "AcaciaRendererAsset2D"
feature_assets = ["render", "overlay"]
"#,
    );
    let config = compile_authored_renderer(&renderer, |reference| match reference {
        "render" => Ok(table("type = \"AcaciaRenderFeature2D\"\norder = 10")),
        "overlay" => Ok(table("type = \"AcaciaUiOverlayFeature\"\norder = 20")),
        _ => unreachable!(),
    })
    .unwrap();

    assert_eq!(config.asset_type.as_deref(), Some("AcaciaRendererAsset2D"));
    assert_eq!(config.y_sort_scale, Some(1.0));
    assert_eq!(config.isometric_angle, Some(45.0));
    assert_eq!(config.features[0].id, "acacia::render2d");
    assert_eq!(config.features[1].id, "acacia::ui_overlay");
}

#[test]
fn rejects_unknown_and_cross_dimension_features() {
    let renderer = table(
        r#"
type = "AcaciaRendererAsset2D"
feature_assets = ["feature"]
"#,
    );
    let error =
        compile_authored_renderer(&renderer, |_| Ok(table("type = \"AcaciaGBufferFeature\"")))
            .unwrap_err();
    assert!(error.contains("cannot be used by AcaciaRendererAsset2D"));

    let error = compile_authored_renderer(&renderer, |_| Ok(table("type = \"MysteryFeature\"")))
        .unwrap_err();
    assert!(error.contains("unknown type"));
}

#[test]
fn rejects_rendering_path_on_2d_renderer() {
    let renderer = table(
        r#"
type = "AcaciaRendererAsset2D"
rendering_path = 2
"#,
    );
    let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

    assert!(error.contains("only valid on AcaciaRendererAsset3D"));
}

#[test]
fn compiles_2d_renderer_without_rendering_path() {
    let renderer = table(
        r#"
type = "AcaciaRendererAsset2D"
"#,
    );
    let config = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap();

    assert_eq!(config.rendering_path, None);
    assert_eq!(config.y_sort_scale, Some(1.0));
    assert_eq!(config.isometric_angle, Some(45.0));
}

#[test]
fn compiles_2d_renderer_with_sort_settings() {
    let renderer = table(
        r#"
type = "AcaciaRendererAsset2D"
y_sort_scale = 100.0
isometric_angle = 30.0
"#,
    );
    let config = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap();

    assert_eq!(config.y_sort_scale, Some(100.0));
    assert_eq!(config.isometric_angle, Some(30.0));
}

#[test]
fn compiles_3d_renderer_with_rendering_path() {
    let renderer = table(
        r#"
type = "AcaciaRendererAsset3D"
rendering_path = 2
"#,
    );
    let config = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap();

    assert_eq!(config.rendering_path, Some(2));
    assert_eq!(config.y_sort_scale, None);
    assert_eq!(config.isometric_angle, None);
}

#[test]
fn rejects_2d_sort_field_on_3d_renderer() {
    let renderer = table(
        r#"
type = "AcaciaRendererAsset3D"
y_sort_scale = 2.0
"#,
    );
    let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

    assert_eq!(
        error,
        "renderer field \"y_sort_scale\" is only valid on AcaciaRendererAsset2D"
    );
}

#[test]
fn rejects_invalid_2d_sort_settings_with_exact_errors() {
    for (field, value, expected) in [
        (
            "y_sort_scale",
            Value::Float(0.0),
            "renderer y_sort_scale must be finite and greater than zero; got 0",
        ),
        (
            "y_sort_scale",
            Value::Float(f64::NAN),
            "renderer y_sort_scale must be finite and greater than zero; got NaN",
        ),
        (
            "isometric_angle",
            Value::Float(-1.0),
            "renderer isometric_angle must be finite and within [0, 90] degrees; got -1",
        ),
        (
            "isometric_angle",
            Value::Float(f64::INFINITY),
            "renderer isometric_angle must be finite and within [0, 90] degrees; got inf",
        ),
    ] {
        let mut renderer = table("type = \"AcaciaRendererAsset2D\"");
        renderer.insert(field.to_string(), value);

        let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

        assert_eq!(error, expected);
    }
}

#[test]
fn rejects_unknown_renderer_field_for_both_dimensions() {
    for asset_type in ["AcaciaRendererAsset2D", "AcaciaRendererAsset3D"] {
        let renderer = table(&format!("type = \"{asset_type}\"\nmystery = true"));
        let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

        assert_eq!(error, "renderer asset has unknown field \"mystery\"");
    }
}

#[test]
fn rejects_render_target_field_on_renderer_asset() {
    let renderer = table(
        r#"
type = "AcaciaRendererAsset3D"
sample_count = 4
"#,
    );
    let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

    assert_eq!(error, "renderer asset has unknown field \"sample_count\"");
}

#[test]
fn applies_catalog_defaults_and_rejects_invalid_settings() {
    let renderer = table(
        r#"
type = "AcaciaRendererAsset3D"
feature_assets = ["bloom"]
"#,
    );
    let config =
        compile_authored_renderer(&renderer, |_| Ok(table("type = \"AcaciaBloomFeature\"")))
            .unwrap();
    assert_eq!(
        config.features[0]
            .settings
            .get("max_iterations")
            .and_then(Value::as_integer),
        Some(6)
    );

    let error = compile_authored_renderer(&renderer, |_| {
        Ok(table("type = \"AcaciaBloomFeature\"\nscatter = 2.0"))
    })
    .unwrap_err();
    assert!(error.contains("scatter"));
}
