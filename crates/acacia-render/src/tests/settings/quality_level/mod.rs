use std::collections::HashMap;

use acacia_app::{AuthoringSettingsProvider, SettingsProvider};
use acacia_binary::Value;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::{BakedQualityLevel, RendererManifest};

use super::*;
use crate::config::{DepthRenderTargetFormat, LdrRenderTargetFormat};
use crate::pipeline::CameraRenderers;
use crate::settings::AcaciaRenderPipelineAsset;
use crate::target_settings::RenderTargetSettings;

fn read(text: &str) -> Result<AcaciaRenderPipelineAsset, SettingsError> {
    AcaciaRenderPipelineAsset::from_value_table(&toml::from_str(text).unwrap())
}

fn invalid_field(text: &str) -> (String, String) {
    match read(text).unwrap_err() {
        SettingsError::InvalidValue { field, message } => (field, message),
        error => panic!("unexpected settings error for {text}: {error}"),
    }
}

#[test]
fn settings_without_levels_read_and_save_none() {
    let settings = read("type = \"acacia.render.renderpipeline\"\nrender_scale = 0.5").unwrap();

    assert!(settings.quality_levels.is_empty());
    assert!(!settings.to_value_table().unwrap().contains_key("quality_levels"));
}

#[test]
fn a_level_saves_only_what_it_sets_and_reads_back_the_same() {
    let level = AcaciaRenderQualityLevel::new()
        .with_default_renderer_for_source(CameraSourceKind::Camera3D, "low-3d")
        .with_renderer_substitution("water-3d", "cheap-water-3d")
        .with_sample_count(2)
        .with_minimum_features(GraphicsFeatures::MULTIVIEW | GraphicsFeatures::CUBE_ARRAY_TEXTURES);

    let table = level.to_table();

    let mut keys: Vec<&str> = table.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "default_camera3d_renderer",
            "minimum_features",
            "renderer_substitutions",
            "sample_count"
        ]
    );
    let names: Vec<&str> = table["minimum_features"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let in_name_order: Vec<&str> = GRAPHICS_FEATURE_NAMES
        .into_iter()
        .filter(|(feature, _)| level.minimum_features().contains(*feature))
        .map(|(_, name)| name)
        .collect();
    assert_eq!(names, in_name_order);
    assert_eq!(names.len(), 2);
    assert_eq!(
        AcaciaRenderQualityLevel::from_table(&table, "quality_levels[0]").unwrap(),
        level
    );
}

#[test]
fn levels_round_trip_through_the_pipeline_settings() {
    let settings = AcaciaRenderPipelineAsset {
        default_camera3d_renderer: "high-3d".to_string(),
        quality_levels: vec![
            AcaciaRenderQualityLevel::new()
                .with_render_scale(0.5)
                .with_hdr_format(HdrRenderTargetFormat::Rg11B10Ufloat),
            AcaciaRenderQualityLevel::new(),
            AcaciaRenderQualityLevel::new()
                .with_default_renderer_for_source(CameraSourceKind::Camera2D, "crisp-2d")
                .with_minimum_features(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT),
        ],
        ..AcaciaRenderPipelineAsset::default()
    };

    let table = settings.to_value_table().unwrap();

    let levels = table["quality_levels"].as_array().unwrap();
    assert_eq!(levels.len(), 3);
    assert!(levels[1].as_table().unwrap().is_empty());
    assert_eq!(
        levels[0].as_table().unwrap()["hdr_format"].as_integer(),
        Some(2),
        "a level saves its HDR format by ordinal, as the pipeline settings do"
    );
    let read_back = AcaciaRenderPipelineAsset::from_value_table(&table).unwrap();
    assert_eq!(read_back.quality_levels, settings.quality_levels);
}

#[test]
fn a_level_replaces_only_the_render_target_values_it_sets() {
    let base = RenderTargetConfig {
        render_scale: Some(1.5),
        hdr_format: Some(HdrRenderTargetFormat::Rgba32Float),
        ldr_format: Some(LdrRenderTargetFormat::Bgra8Unorm),
        depth_format: Some(DepthRenderTargetFormat::Depth24Plus),
        sample_count: Some(4),
    };

    let sampled = AcaciaRenderQualityLevel::new().with_sample_count(1);
    assert_eq!(
        sampled.render_target_over(&base),
        RenderTargetConfig {
            sample_count: Some(1),
            ..base.clone()
        }
    );
    let scaled = AcaciaRenderQualityLevel::new()
        .with_render_scale(0.5)
        .with_hdr_format(HdrRenderTargetFormat::Rg11B10Ufloat);
    assert_eq!(
        scaled.render_target_over(&base),
        RenderTargetConfig {
            render_scale: Some(0.5),
            hdr_format: Some(HdrRenderTargetFormat::Rg11B10Ufloat),
            ..base.clone()
        }
    );
    assert_eq!(AcaciaRenderQualityLevel::new().render_target_over(&base), base);
}

#[test]
fn a_level_names_renderers_by_kind_and_substitutes_each_renderer_once() {
    let level = AcaciaRenderQualityLevel::new()
        .with_default_renderer_for_source(CameraSourceKind::Camera2D, "low-2d")
        .with_renderer_substitution("water-3d", "plain-water-3d")
        .with_renderer_substitution("glass-3d", "plain-glass-3d")
        .with_renderer_substitution("water-3d", "flat-water-3d");

    assert_eq!(
        level.default_renderer_for_source(CameraSourceKind::Camera2D),
        Some("low-2d")
    );
    assert_eq!(level.default_renderer_for_source(CameraSourceKind::Camera3D), None);
    assert_eq!(
        level.renderer_substitutions(),
        [
            ("glass-3d".to_string(), "plain-glass-3d".to_string()),
            ("water-3d".to_string(), "flat-water-3d".to_string()),
        ]
    );
}

#[test]
fn an_empty_renderer_reference_sets_no_default() {
    let settings =
        read("[[quality_levels]]\ndefault_camera3d_renderer = \"\"\ndefault_camera2d_renderer = \"  \"").unwrap();

    let level = &settings.quality_levels[0];
    assert_eq!(level, &AcaciaRenderQualityLevel::new());
    assert!(level.to_table().is_empty());
}

#[test]
fn an_invalid_level_value_names_the_level_field() {
    for (text, field, message) in [
        ("quality_levels = 1", "quality_levels", "array"),
        ("quality_levels = [1]", "quality_levels[0]", "table"),
        (
            "[[quality_levels]]\n[[quality_levels]]\nsample_count = 3",
            "quality_levels[1].sample_count",
            "1, 2, 4, or 8",
        ),
        (
            "[[quality_levels]]\nrender_scale = 0.0",
            "quality_levels[0].render_scale",
            "greater than zero",
        ),
        (
            "[[quality_levels]]\nhdr_format = 9",
            "quality_levels[0].hdr_format",
            "unsupported value 9",
        ),
        (
            "[[quality_levels]]\ndefault_camera2d_renderer = 4",
            "quality_levels[0].default_camera2d_renderer",
            "string",
        ),
        (
            "[[quality_levels]]\nminimum_features = [\"WARP_DRIVE\"]",
            "quality_levels[0].minimum_features",
            "unknown graphics feature \"WARP_DRIVE\"",
        ),
        (
            "[[quality_levels]]\nminimum_features = \"MULTIVIEW\"",
            "quality_levels[0].minimum_features",
            "array",
        ),
        (
            "[[quality_levels]]\nminimum_features = [7]",
            "quality_levels[0].minimum_features",
            "array",
        ),
        (
            "[[quality_levels]]\nrenderer_substitutions = [\"water\"]",
            "quality_levels[0].renderer_substitutions",
            "table",
        ),
        (
            "[[quality_levels]]\nrenderer_substitutions = { water = 3 }",
            "quality_levels[0].renderer_substitutions.water",
            "renderer reference",
        ),
    ] {
        let (found_field, found_message) = invalid_field(text);
        assert_eq!(found_field, field, "{text}");
        assert!(found_message.contains(message), "{text}: {found_message}");
    }
}

#[test]
fn saving_a_level_with_an_invalid_render_target_is_an_error() {
    let settings = AcaciaRenderPipelineAsset {
        quality_levels: vec![AcaciaRenderQualityLevel::new().with_sample_count(3)],
        ..AcaciaRenderPipelineAsset::default()
    };

    assert!(settings.to_value_table().is_err());
    assert!(settings.prepare_apply(&World::new()).is_err());
}

#[test]
fn the_schema_lists_the_levels_as_records_of_what_a_level_sets() {
    let schema = AcaciaRenderPipelineAsset::schema();
    let field = schema
        .sections
        .iter()
        .flat_map(|section| &section.fields)
        .find(|field| field.key == "quality_levels")
        .expect("the schema has the quality levels");

    let SettingsFieldType::List { element } = &field.field_type else {
        panic!("the quality levels are a list, got {:?}", field.field_type);
    };
    let SettingsFieldType::Record { fields } = &element.field_type else {
        panic!("a quality level is a record, got {:?}", element.field_type);
    };
    let keys: Vec<&str> = fields.iter().map(|field| field.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "default_camera3d_renderer",
            "default_camera2d_renderer",
            "render_scale",
            "sample_count",
            "hdr_format",
            "minimum_features"
        ]
    );
    assert_eq!(
        fields[4].variants.as_deref(),
        Some(
            &[
                "Rgba16Float".to_string(),
                "Rgba32Float".to_string(),
                "Rg11B10Ufloat".to_string()
            ][..]
        )
    );
}

#[test]
fn applying_the_settings_installs_the_render_target_of_the_assembled_level() {
    let settings = AcaciaRenderPipelineAsset {
        render_target: RenderTargetConfig {
            render_scale: Some(1.0),
            sample_count: Some(4),
            ..RenderTargetConfig::default()
        },
        quality_levels: vec![AcaciaRenderQualityLevel::new().with_sample_count(1)],
        ..AcaciaRenderPipelineAsset::default()
    };
    let applied = |level: Option<usize>| {
        let mut world = World::new();
        let mut renderers = CameraRenderers::default();
        let manifest = RendererManifest {
            quality_levels: vec![BakedQualityLevel::default()],
            ..RendererManifest::default()
        };
        renderers.assembled_at(manifest, level, HashMap::<AssetId, AssetId>::new());
        world.insert_resource(renderers);
        let apply = settings.clone().prepare_apply(&world).unwrap();
        apply(&mut world);
        *world.resource::<RenderTargetSettings>()
    };

    assert_eq!(applied(Some(0)).sample_count, 1);
    assert_eq!(applied(None).sample_count, 4);
}
