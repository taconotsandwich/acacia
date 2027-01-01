use super::*;
use crate::{ColorVision, DepthRenderTargetFormat, HdrRenderTargetFormat, LdrRenderTargetFormat};
use acacia_rhi::TextureFormat;

#[test]
fn render_pipeline_settings_round_trip() {
    let table: Table = toml::from_str("type = \"acacia.render.renderpipeline\"\ndefault_camera3d_renderer = \"renderer-3d\"\ndefault_camera2d_renderer = \"renderer-2d\"")
        .unwrap();
    let settings = AcaciaRenderPipelineAsset::from_settings_table(&table).unwrap();
    assert_eq!(settings.default_camera3d_renderer, "renderer-3d");
    assert_eq!(settings.default_camera2d_renderer, "renderer-2d");
    assert_eq!(
        settings.default_renderer_for_source(CameraSourceKind::Camera3D),
        "renderer-3d"
    );
    assert_eq!(
        settings.default_renderer_for_source(CameraSourceKind::Camera2D),
        "renderer-2d"
    );

    let serialized = settings.to_value_table().unwrap();
    assert_eq!(
        serialized.get("default_camera3d_renderer").and_then(Value::as_str),
        Some("renderer-3d")
    );
    assert_eq!(
        serialized.get("default_camera2d_renderer").and_then(Value::as_str),
        Some("renderer-2d")
    );
}

#[test]
fn render_pipeline_settings_reject_malformed_present_fields() {
    let mut wrong_renderer_type = Table::new();
    wrong_renderer_type.insert("default_camera3d_renderer".to_string(), Value::Integer(1));
    assert!(AcaciaRenderPipelineAsset::from_value_table(&wrong_renderer_type).is_err());

    let mut wrong_asset_type = Table::new();
    wrong_asset_type.insert("type".to_string(), Value::String("OtherSettings".to_string()));
    assert!(AcaciaRenderPipelineAsset::from_settings_table(&wrong_asset_type).is_err());
}

#[test]
fn authored_render_target_round_trips_and_prepared_apply_installs_resource() {
    let table: Table = toml::from_str(
        r#"
type = "acacia.render.renderpipeline"
render_scale = 0.5
hdr_format = 1
ldr_format = 3
depth_format = 1
sample_count = 4
"#,
    )
    .unwrap();
    let settings = AcaciaRenderPipelineAsset::from_settings_table(&table).unwrap();
    assert_eq!(settings.render_target.render_scale, Some(0.5));
    assert_eq!(
        settings.render_target.hdr_format,
        Some(HdrRenderTargetFormat::Rgba32Float)
    );
    assert_eq!(
        settings.render_target.ldr_format,
        Some(LdrRenderTargetFormat::Bgra8Unorm)
    );
    assert_eq!(
        settings.render_target.depth_format,
        Some(DepthRenderTargetFormat::Depth24Plus)
    );
    assert_eq!(settings.render_target.sample_count, Some(4));

    let serialized = settings.to_value_table().unwrap();
    assert_eq!(serialized.get("render_scale").and_then(Value::as_float), Some(0.5));
    assert_eq!(serialized.get("hdr_format").and_then(Value::as_integer), Some(1));
    assert_eq!(serialized.get("ldr_format").and_then(Value::as_integer), Some(3));
    assert_eq!(serialized.get("depth_format").and_then(Value::as_integer), Some(1));
    assert_eq!(serialized.get("sample_count").and_then(Value::as_integer), Some(4));
    assert!(!serialized.contains_key("render_target"));

    let round_tripped = AcaciaRenderPipelineAsset::from_value_table(&serialized).unwrap();
    assert_eq!(round_tripped, settings);
    let expected_settings = round_tripped.clone();
    let mut world = World::new();
    let apply = round_tripped.prepare_apply(&world).unwrap();
    apply(&mut world);

    assert!(
        world
            .get_resource::<AcaciaRenderPipelineAsset>()
            .is_some_and(|settings| *settings == expected_settings)
    );
    assert!(
        world
            .get_resource::<RenderTargetSettings>()
            .is_some_and(|settings| *settings
                == RenderTargetSettings {
                    render_scale: 0.5,
                    hdr_format: TextureFormat::Rgba32Float,
                    ldr_format: TextureFormat::Bgra8Unorm,
                    depth_format: TextureFormat::Depth24Plus,
                    sample_count: 4,
                })
    );
}

#[test]
fn authored_render_target_rejects_unsupported_sample_count() {
    let table: Table = toml::from_str("sample_count = 3").unwrap();
    let error = AcaciaRenderPipelineAsset::from_value_table(&table).unwrap_err();

    let SettingsError::InvalidValue { field, message } = error else {
        panic!("unexpected settings error: {error}");
    };
    assert_eq!(field, "sample_count");
    assert!(message.contains("render pipeline sample_count must be 1, 2, 4, or 8"));
}

#[test]
fn render_pipeline_settings_schema_uses_concrete_renderer_asset_refs() {
    let schema = AcaciaRenderPipelineAsset::schema();
    let field = &schema.sections[0].fields[0];
    assert_eq!(field.key, "default_camera3d_renderer");
    assert_eq!(
        field.field_type,
        SettingsFieldType::AssetRef {
            asset_type: Some("acacia.render.renderer3d".to_string())
        }
    );
    let field = &schema.sections[0].fields[1];
    assert_eq!(field.key, "default_camera2d_renderer");
    assert_eq!(
        field.field_type,
        SettingsFieldType::AssetRef {
            asset_type: Some("acacia.render.renderer2d".to_string())
        }
    );
}

#[test]
fn camera3d_exposure_mode_defaults_to_fixed_unless_the_project_sets_one() {
    let unset = AcaciaRenderPipelineAsset::from_value_table(&Table::new()).unwrap();
    assert_eq!(unset.default_camera3d_exposure_mode, ExposureMode::Fixed);

    let table: Table =
        toml::from_str("type = \"acacia.render.renderpipeline\"\ndefault_camera3d_exposure_mode = 1").unwrap();
    let settings = AcaciaRenderPipelineAsset::from_value_table(&table).unwrap();
    assert_eq!(settings.default_camera3d_exposure_mode, ExposureMode::Automatic);
    let serialized = settings.to_value_table().unwrap();
    assert_eq!(
        serialized
            .get("default_camera3d_exposure_mode")
            .and_then(Value::as_integer),
        Some(1)
    );
    assert_eq!(
        AcaciaRenderPipelineAsset::from_value_table(&serialized).unwrap(),
        settings
    );

    let physical: Table = toml::from_str("default_camera3d_exposure_mode = 2").unwrap();
    assert_eq!(
        AcaciaRenderPipelineAsset::from_value_table(&physical)
            .unwrap()
            .default_camera3d_exposure_mode,
        ExposureMode::Physical
    );

    for invalid in [
        "default_camera3d_exposure_mode = 3",
        "default_camera3d_exposure_mode = -1",
        "default_camera3d_exposure_mode = \"Automatic\"",
    ] {
        let table: Table = toml::from_str(invalid).unwrap();
        let error = AcaciaRenderPipelineAsset::from_value_table(&table).unwrap_err();
        let SettingsError::InvalidValue { field, .. } = error else {
            panic!("unexpected settings error for {invalid}: {error}");
        };
        assert_eq!(field, "default_camera3d_exposure_mode", "{invalid}");
    }
}

#[test]
fn render_pipeline_settings_schema_names_every_target_format_in_ordinal_order() {
    let schema = AcaciaRenderPipelineAsset::schema();
    let variants = |key: &str| {
        schema
            .sections
            .iter()
            .flat_map(|section| &section.fields)
            .find(|field| field.key == key)
            .and_then(|field| field.variants.clone())
            .unwrap_or_else(|| panic!("the schema lists the {key} variants"))
    };
    assert_eq!(variants("hdr_format"), ["Rgba16Float", "Rgba32Float", "Rg11B10Ufloat"]);
    assert_eq!(
        variants("ldr_format"),
        ["Rgba8UnormSrgb", "Bgra8UnormSrgb", "Rgba8Unorm", "Bgra8Unorm"]
    );
    assert_eq!(
        variants("depth_format"),
        ["Depth32Float", "Depth24Plus", "Depth24PlusStencil8"]
    );
}

#[test]
fn render_pipeline_settings_schema_offers_every_exposure_mode() {
    let schema = AcaciaRenderPipelineAsset::schema();
    let field = schema
        .sections
        .iter()
        .flat_map(|section| &section.fields)
        .find(|field| field.key == "default_camera3d_exposure_mode")
        .expect("the schema has the default exposure mode");
    assert_eq!(field.field_type, SettingsFieldType::Enum);
    assert_eq!(
        field.variants.as_deref(),
        Some(&["Fixed".to_string(), "Automatic".to_string(), "Physical".to_string()][..])
    );
}

#[test]
fn color_vision_starts_off_unless_the_project_sets_it() {
    let unset = AcaciaRenderPipelineAsset::from_value_table(&Table::new()).unwrap();
    assert_eq!(unset.color_vision, ColorVisionFilter::default());

    let table: Table = toml::from_str(
        "type = \"acacia.render.renderpipeline\"\ncolor_vision_deficiency = 2\ncolor_vision_mode = 1\n\
         color_vision_strength = 0.5",
    )
    .unwrap();
    let settings = AcaciaRenderPipelineAsset::from_settings_table(&table).unwrap();
    assert_eq!(
        settings.color_vision,
        ColorVisionFilter {
            deficiency: ColorVisionDeficiency::Tritanopia,
            mode: ColorVisionMode::Simulate,
            strength: 0.5,
        }
    );

    let serialized = settings.to_value_table().unwrap();
    assert_eq!(
        serialized.get("color_vision_deficiency").and_then(Value::as_integer),
        Some(2)
    );
    assert_eq!(serialized.get("color_vision_mode").and_then(Value::as_integer), Some(1));
    assert_eq!(
        serialized.get("color_vision_strength").and_then(Value::as_float),
        Some(0.5)
    );
    assert_eq!(
        AcaciaRenderPipelineAsset::from_value_table(&serialized).unwrap(),
        settings
    );
}

#[test]
fn applying_the_settings_again_keeps_the_players_color_vision_choice() {
    let mut world = World::new();
    let mut choice = ColorVision::default();
    choice.set_mode(Some(ColorVisionMode::Correct));
    world.insert_resource(choice);

    for (deficiency, strength) in [(1, 0.5), (2, 0.25)] {
        let table: Table = toml::from_str(&format!(
            "type = \"acacia.render.renderpipeline\"\ncolor_vision_deficiency = {deficiency}\n\
             color_vision_mode = 1\ncolor_vision_strength = {strength}"
        ))
        .unwrap();
        let settings = AcaciaRenderPipelineAsset::from_settings_table(&table).unwrap();
        let authored = settings.color_vision;
        let apply = settings.prepare_apply(&world).unwrap();
        apply(&mut world);

        assert_eq!(*world.resource::<ColorVision>(), choice);
        assert_eq!(world.resource::<AcaciaRenderPipelineAsset>().color_vision, authored);
        assert_eq!(
            choice.over(authored),
            ColorVisionFilter {
                mode: ColorVisionMode::Correct,
                ..authored
            }
        );
    }
}

#[test]
fn color_vision_settings_reject_values_outside_their_range() {
    for (invalid, key) in [
        ("color_vision_deficiency = 3", "color_vision_deficiency"),
        ("color_vision_deficiency = -1", "color_vision_deficiency"),
        ("color_vision_mode = 3", "color_vision_mode"),
        ("color_vision_mode = \"Correct\"", "color_vision_mode"),
        ("color_vision_strength = 1.5", "color_vision_strength"),
        ("color_vision_strength = -0.5", "color_vision_strength"),
        ("color_vision_strength = nan", "color_vision_strength"),
    ] {
        let table: Table = toml::from_str(invalid).unwrap();
        let error = AcaciaRenderPipelineAsset::from_value_table(&table).unwrap_err();
        let SettingsError::InvalidValue { field, .. } = error else {
            panic!("unexpected settings error for {invalid}: {error}");
        };
        assert_eq!(field, key, "{invalid}");
    }
}

#[test]
fn render_pipeline_settings_schema_offers_every_color_vision_choice() {
    let schema = AcaciaRenderPipelineAsset::schema();
    let field = |key: &str| {
        schema
            .sections
            .iter()
            .flat_map(|section| &section.fields)
            .find(|field| field.key == key)
            .cloned()
            .unwrap_or_else(|| panic!("the schema has {key}"))
    };
    assert_eq!(
        field("color_vision_mode").variants.as_deref(),
        Some(&["Off".to_string(), "Simulate".to_string(), "Correct".to_string()][..])
    );
    assert_eq!(
        field("color_vision_deficiency").variants.as_deref(),
        Some(
            &[
                "Protanopia".to_string(),
                "Deuteranopia".to_string(),
                "Tritanopia".to_string()
            ][..]
        )
    );
    let strength = field("color_vision_strength");
    assert_eq!(strength.field_type, SettingsFieldType::Float);
    assert_eq!(strength.range, Some(SettingsRange { min: 0.0, max: 1.0 }));
}
