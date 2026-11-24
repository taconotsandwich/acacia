#![cfg(all(
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "import-worker-fixtures"
))]

//! Integration tests for sprite import and atlas emission.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_animation3d::AnimationClip3D;
use acacia_asset::{
    AssetKey, ImportAnalyzeRequest, ImportExecuteRequest, ImportManifest, ImportRole, ImportTarget,
    ImporterSettingValue, ImporterSettings,
};
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use image::ImageEncoder;

use crate::pipeline::ImportPipeline;
use crate::registry::ImporterRegistry;

fn temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let path = std::env::temp_dir()
        .join(format!("acacia-render2d-int-{label}-{id}"))
        .join("assets");
    fs::create_dir_all(&path).expect("create temp dir");
    path.canonicalize().expect("canonical temp dir")
}

/// Where one test's source lives, how the registry names it, and where its
/// outputs go.
struct RequestPaths<'a> {
    source: &'a Path,
    output_dir: &'a Path,
    asset_dir: &'a Path,
    registry_path: &'a str,
}

#[derive(serde::Deserialize)]
struct StoredSpriteAnimationClipOutput {
    frames: Vec<AssetId>,
    frame_durations: Vec<f32>,
    repeat_count: u32,
    direction: String,
}

#[derive(serde::Deserialize)]
struct StoredSpriteOutput {
    mesh: Option<StoredSpriteMeshOutput>,
    normal_map: Option<AssetId>,
}

#[derive(serde::Deserialize)]
struct StoredSpriteMeshOutput {
    vertices: Vec<[f32; 2]>,
    indices: Vec<u16>,
}

#[derive(serde::Deserialize)]
struct StoredTextureAtlasOutput {
    width: u32,
    height: u32,
    sprites: Vec<StoredAtlasEntryOutput>,
}

#[derive(serde::Deserialize)]
struct StoredAtlasEntryOutput {
    name: String,
    rect: StoredRectOutput,
}

#[derive(serde::Deserialize, Debug)]
struct StoredRectOutput {
    min: [f32; 2],
    max: [f32; 2],
}

impl StoredRectOutput {
    fn intersects(&self, other: &Self) -> bool {
        self.min[0] < other.max[0]
            && self.max[0] > other.min[0]
            && self.min[1] < other.max[1]
            && self.max[1] > other.min[1]
    }
}

fn execute_request(
    registry: &ImporterRegistry,
    asset_id: AssetId,
    paths: RequestPaths<'_>,
    target: ImportTarget,
) -> ImportExecuteRequest {
    execute_request_with_settings(
        registry,
        asset_id,
        paths,
        target,
        registry
            .resolve_by_id("image")
            .expect("image importer in worker catalog")
            .settings_schema()
            .defaults(),
    )
}

fn execute_request_with_settings(
    registry: &ImporterRegistry,
    asset_id: AssetId,
    paths: RequestPaths<'_>,
    target: ImportTarget,
    settings: ImporterSettings,
) -> ImportExecuteRequest {
    let source_key = AssetKey::project(paths.registry_path).unwrap();
    let asset_ids_by_key = BTreeMap::from([(source_key.clone(), asset_id)]);
    let analyze_request = ImportAnalyzeRequest::new(
        asset_id,
        source_key,
        paths.source.to_string_lossy(),
        paths.asset_dir.to_string_lossy(),
        settings,
        target,
        asset_ids_by_key,
    )
    .unwrap();
    materialized_execute_request(registry, "image", &analyze_request, paths.output_dir)
}

fn materialized_execute_request(
    registry: &ImporterRegistry,
    importer_id: &str,
    analyze_request: &ImportAnalyzeRequest,
    output_dir: &Path,
) -> ImportExecuteRequest {
    let manifest = ImportManifest::new(analyze_request.target().clone());
    let action = registry
        .materialize_action(importer_id, analyze_request, &manifest)
        .expect("materialize test action");
    ImportExecuteRequest::new(
        action,
        analyze_request.source_path(),
        output_dir.to_string_lossy(),
        analyze_request.asset_root(),
    )
    .unwrap()
}

fn sprite_settings(
    registry: &ImporterRegistry,
    mode: &str,
    configure: impl FnOnce(&mut Table),
) -> ImporterSettings {
    sprite_and_texture_settings(registry, mode, configure, |_| {})
}

fn sprite_and_texture_settings(
    registry: &ImporterRegistry,
    mode: &str,
    configure_sprite: impl FnOnce(&mut Table),
    configure_texture: impl FnOnce(&mut Table),
) -> ImporterSettings {
    let defaults = registry
        .resolve_by_id("image")
        .expect("image importer in worker catalog")
        .settings_schema()
        .defaults();
    let mut root = defaults.values().clone();
    root.insert(
        "asset_kind".to_string(),
        ImporterSettingValue::String("sprite".to_string()),
    );
    let sprite = root
        .get_mut("sprite")
        .and_then(ImporterSettingValue::as_table_mut)
        .expect("sprite settings table");
    sprite.insert(
        "mode".to_string(),
        ImporterSettingValue::String(mode.to_string()),
    );
    configure_sprite(sprite);
    let texture = root
        .get_mut("texture")
        .and_then(ImporterSettingValue::as_table_mut)
        .expect("texture settings table");
    configure_texture(texture);
    ImporterSettings::new(root).expect("valid sprite settings")
}

fn texture_settings(
    registry: &ImporterRegistry,
    configure: impl FnOnce(&mut Table),
) -> ImporterSettings {
    let defaults = registry
        .resolve_by_id("image")
        .expect("image importer in worker catalog")
        .settings_schema()
        .defaults();
    let mut root = defaults.values().clone();
    let texture = root
        .get_mut("texture")
        .and_then(ImporterSettingValue::as_table_mut)
        .expect("texture settings table");
    configure(texture);
    ImporterSettings::new(root).expect("valid texture settings")
}

fn image_registry(target: ImportTarget) -> ImporterRegistry {
    crate::test_support::fixture_importer_registry(
        target,
        &[
            "acacia-rendering",
            "acacia-rendering2d",
            "acacia-animation2d",
        ],
    )
}

fn frame(id: &str, name: &str, rect: [i64; 4]) -> Value {
    Value::Table(
        [
            ("id".to_string(), Value::String(id.to_string())),
            ("name".to_string(), Value::String(name.to_string())),
            (
                "rect".to_string(),
                Value::Array(rect.into_iter().map(Value::Integer).collect()),
            ),
            (
                "pivot".to_string(),
                Value::Array([0.5, 0.5].into_iter().map(Value::Float).collect()),
            ),
            (
                "border".to_string(),
                Value::Array([0.0; 4].into_iter().map(Value::Float).collect()),
            ),
            ("outline".to_string(), Value::Array(Vec::new())),
            ("physics".to_string(), Value::Array(Vec::new())),
        ]
        .into_iter()
        .collect(),
    )
}

fn write_solid_png(path: &Path, w: u32, h: u32, color: [u8; 4]) {
    let pixels: Vec<u8> = (0..w * h).flat_map(|_| color).collect();
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(&pixels, w, h, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(path, &buf).expect("write png");
}

fn write_two_island_png(path: &Path) {
    // 8x4 image: opaque pixels on left 2 columns AND right 2 columns, separated
    // by transparent middle.
    let w = 8u32;
    let h = 4u32;
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let opaque = !(2..6).contains(&x);
            let i = ((y * w + x) * 4) as usize;
            if opaque {
                pixels[i] = 255;
                pixels[i + 1] = 255;
                pixels[i + 2] = 255;
                pixels[i + 3] = 255;
            }
        }
    }
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(&pixels, w, h, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(path, &buf).expect("write png");
}

#[test]
fn texture_asset_kind_produces_single_texture_output() {
    let asset_dir = temp_dir("texture");
    let cache_dir = temp_dir("texture-cache");
    let source = asset_dir.join("plain.png");
    write_solid_png(&source, 4, 4, [255, 255, 255, 255]);

    let registry = image_registry(ImportTarget::default());
    let ctx = execute_request(
        &registry,
        AssetId::new(),
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/plain.png",
        },
        ImportTarget::default(),
    );
    let result = registry.execute("image", &ctx, &mut ()).expect("import");
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "acacia.image.texture");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn single_sprite_settings_emit_one_sprite_and_atlas() {
    let asset_dir = temp_dir("single");
    let cache_dir = temp_dir("single-cache");
    let source = asset_dir.join("plain.png");
    write_solid_png(&source, 8, 8, [200, 50, 50, 255]);
    let registry = image_registry(ImportTarget::default());
    let ctx = execute_request_with_settings(
        &registry,
        AssetId::new(),
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/plain.png",
        },
        ImportTarget::default(),
        sprite_settings(&registry, "single", |_| {}),
    );
    let result = registry.execute("image", &ctx, &mut ()).expect("import");
    assert_eq!(result.outputs.len(), 3);
    let types: Vec<&str> = result
        .outputs
        .iter()
        .map(|o| o.type_name.as_str())
        .collect();
    assert_eq!(
        types,
        vec![
            "acacia.image.texture",
            "acacia.render2d.sprite",
            "acacia.render2d.textureatlas"
        ]
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn grid_mode_emits_one_sprite_per_cell() {
    let asset_dir = temp_dir("grid");
    let cache_dir = temp_dir("grid-cache");
    let source = asset_dir.join("sheet.png");
    write_solid_png(&source, 32, 16, [255, 255, 255, 255]);
    let registry = image_registry(ImportTarget::default());
    let ctx = execute_request_with_settings(
        &registry,
        AssetId::new(),
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/sheet.png",
        },
        ImportTarget::default(),
        sprite_settings(&registry, "grid", |sprite| {
            sprite
                .get_mut("grid")
                .and_then(Value::as_table_mut)
                .expect("grid settings")
                .insert(
                    "cell_size".to_string(),
                    Value::Array(vec![Value::Integer(16), Value::Integer(16)]),
                );
        }),
    );
    let result = registry.execute("image", &ctx, &mut ()).expect("import");
    // 1 image + 2 sprites + 1 atlas = 4.
    assert_eq!(result.outputs.len(), 4);
    let sprite_outs: Vec<_> = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "acacia.render2d.sprite")
        .collect();
    assert_eq!(sprite_outs.len(), 2);

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn manual_mode_uses_per_frame_entries() {
    let asset_dir = temp_dir("manual");
    let cache_dir = temp_dir("manual-cache");
    let source = asset_dir.join("hero.png");
    write_solid_png(&source, 32, 16, [255, 255, 255, 255]);
    let registry = image_registry(ImportTarget::default());
    let ctx = execute_request_with_settings(
        &registry,
        AssetId::new(),
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/hero.png",
        },
        ImportTarget::default(),
        sprite_settings(&registry, "manual", |sprite| {
            sprite.insert(
                "frames".to_string(),
                Value::Array(vec![
                    frame("idle0", "idle_0", [0, 0, 16, 16]),
                    frame("idle1", "idle_1", [16, 0, 16, 16]),
                ]),
            );
        }),
    );
    let result = registry.execute("image", &ctx, &mut ()).expect("import");
    assert_eq!(result.outputs.len(), 4);
    // Verify the binary atlas records both sprites.
    let atlas_path = result
        .outputs
        .iter()
        .find(|o| o.type_name == "acacia.render2d.textureatlas")
        .expect("atlas")
        .output_path
        .clone();
    let atlas_bytes = fs::read(&atlas_path).expect("atlas cache");
    let stored: StoredTextureAtlasOutput = acacia_binary::from_value(
        acacia_binary::binary_value::decode(&atlas_bytes).expect("decode atlas AVAL"),
    )
    .expect("parse atlas");
    assert_eq!(stored.sprites.len(), 2);
    assert!(stored.sprites.iter().any(|s| s.name == "idle_0"));
    assert!(stored.sprites.iter().any(|s| s.name == "idle_1"));

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn polygon_mode_writes_sprite_with_mesh() {
    let asset_dir = temp_dir("polygon");
    let cache_dir = temp_dir("polygon-cache");
    let source = asset_dir.join("hex.png");
    write_solid_png(&source, 16, 16, [120, 120, 120, 255]);
    let registry = image_registry(ImportTarget::default());
    let ctx = execute_request_with_settings(
        &registry,
        AssetId::new(),
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/hex.png",
        },
        ImportTarget::default(),
        sprite_settings(&registry, "polygon", |sprite| {
            sprite
                .get_mut("polygon")
                .and_then(Value::as_table_mut)
                .expect("polygon settings")
                .insert("sides".to_string(), Value::Integer(6));
        }),
    );
    let result = registry.execute("image", &ctx, &mut ()).expect("import");
    // 1 image + 1 sprite + 1 atlas = 3.
    assert_eq!(result.outputs.len(), 3);
    let sprite = result
        .outputs
        .iter()
        .find(|o| o.type_name == "acacia.render2d.sprite")
        .expect("sprite output");
    let sprite_bytes = fs::read(&sprite.output_path).expect("sprite cache");
    let stored: StoredSpriteOutput = acacia_binary::from_value(
        acacia_binary::binary_value::decode(&sprite_bytes).expect("decode sprite AVAL"),
    )
    .expect("parse sprite");
    let mesh = stored.mesh.expect("polygon mesh");
    assert_eq!(mesh.vertices.len(), 6, "hexagon has 6 vertices");
    assert_eq!(mesh.indices.len(), 12, "4 triangles = 12 indices");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn automatic_mode_finds_alpha_islands() {
    let asset_dir = temp_dir("automatic");
    let cache_dir = temp_dir("automatic-cache");
    let source = asset_dir.join("islands.png");
    write_two_island_png(&source);
    let registry = image_registry(ImportTarget::default());
    let ctx = execute_request_with_settings(
        &registry,
        AssetId::new(),
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/islands.png",
        },
        ImportTarget::default(),
        sprite_settings(&registry, "automatic", |_| {}),
    );
    let result = registry.execute("image", &ctx, &mut ()).expect("import");
    // 1 image + 2 sprites + 1 atlas = 4.
    assert_eq!(result.outputs.len(), 4);
    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// `id`-pinned sprite ids do not move when `name` is renamed; renaming the
/// `id` itself does change the resulting subasset id.
#[test]
fn stable_id_survives_name_rename() {
    let asset_dir = temp_dir("stable");
    let cache_dir = temp_dir("stable-cache");
    let source = asset_dir.join("hero.png");
    write_solid_png(&source, 8, 8, [255, 255, 255, 255]);

    let registry = image_registry(ImportTarget::default());
    let asset_id = AssetId::new();
    let ctx = execute_request_with_settings(
        &registry,
        asset_id,
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/hero.png",
        },
        ImportTarget::default(),
        sprite_settings(&registry, "manual", |sprite| {
            sprite.insert(
                "frames".to_string(),
                Value::Array(vec![frame("first_id", "name_a", [0, 0, 8, 8])]),
            );
        }),
    );
    let result_one = registry
        .execute("image", &ctx, &mut ())
        .expect("first import");
    let id_one = result_one
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/first_id.acaciadata"))
        .expect("sprite output")
        .asset_id;

    let ctx_two = execute_request_with_settings(
        &registry,
        asset_id,
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/hero.png",
        },
        ImportTarget::default(),
        sprite_settings(&registry, "manual", |sprite| {
            sprite.insert(
                "frames".to_string(),
                Value::Array(vec![frame("first_id", "name_b", [0, 0, 8, 8])]),
            );
        }),
    );
    let result_two = registry
        .execute("image", &ctx_two, &mut ())
        .expect("second import");
    let id_two = result_two
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/first_id.acaciadata"))
        .expect("sprite output stable")
        .asset_id;
    assert_eq!(
        id_one, id_two,
        "stable id must produce identical subasset id"
    );

    let ctx_three = execute_request_with_settings(
        &registry,
        asset_id,
        RequestPaths {
            source: &source,
            output_dir: &cache_dir,
            asset_dir: &asset_dir,
            registry_path: "assets/hero.png",
        },
        ImportTarget::default(),
        sprite_settings(&registry, "manual", |sprite| {
            sprite.insert(
                "frames".to_string(),
                Value::Array(vec![frame("different_id", "name_b", [0, 0, 8, 8])]),
            );
        }),
    );
    let result_three = registry
        .execute("image", &ctx_three, &mut ())
        .expect("third import");
    let id_three = result_three
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/different_id.acaciadata"))
        .expect("renamed sprite output")
        .asset_id;
    assert_ne!(id_one, id_three, "changing id must change subasset id");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

include!("sprite/cases_b.rs");
include!("sprite/cases_c.rs");
