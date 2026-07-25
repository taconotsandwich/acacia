#![cfg(all(feature = "acacia-render2d", feature = "import-worker-fixtures"))]

//! Integration tests for the `.spritesheet` (TexturePacker / ShoeBox JSON)
//! importer. Fixtures are generated at test time — no committed binaries.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetKey, ImportAnalyzeRequest, ImportExecuteRequest, ImportManifest, ImportTarget,
};
use acacia_core::AssetId;
use acacia_import::ImporterRegistry;
use acacia_render2d::sprite_asset::{StoredSprite, StoredTextureAtlas};
use image::ImageEncoder;

mod support;

fn temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let path = std::env::temp_dir()
        .join(format!("acacia-render2d-spritesheet-int-{label}-{id}"))
        .join("assets");
    fs::create_dir_all(&path).expect("create temp dir");
    path.canonicalize().expect("canonical temp dir")
}

fn write_solid_png(path: &Path, w: u32, h: u32, color: [u8; 4]) {
    let pixels: Vec<u8> = (0..w * h).flat_map(|_| color).collect();
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(&pixels, w, h, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(path, &buf).expect("write png");
}

fn run(asset_dir: &Path, descriptor: &Path) -> acacia_asset::ImportResult {
    let cache_dir = temp_dir("cache");
    let asset_id = AssetId::new();
    let source_path = descriptor
        .strip_prefix(asset_dir)
        .expect("descriptor must be below asset root")
        .to_str()
        .expect("descriptor path must be UTF-8");
    let source_key = AssetKey::project(source_path).unwrap();
    let registry = support::importer_registry(ImportTarget::default(), &["acacia-render2d"]);
    let settings = registry
        .resolve_by_id("sprite-sheet")
        .expect("sprite-sheet importer in worker catalog")
        .settings_schema()
        .defaults();
    let analyze_request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        descriptor.to_string_lossy(),
        asset_dir.to_string_lossy(),
        settings,
        ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap();
    let ctx = materialized_request(&registry, &analyze_request, &cache_dir);
    let result = registry
        .execute("sprite-sheet", &ctx)
        .expect("spritesheet import should succeed");
    let _ = cache_dir;
    result
}

fn materialized_request(
    registry: &ImporterRegistry,
    analyze_request: &ImportAnalyzeRequest,
    output_dir: &Path,
) -> ImportExecuteRequest {
    let manifest = ImportManifest::new(analyze_request.target().clone());
    let action = registry
        .materialize_action("sprite-sheet", analyze_request, &manifest)
        .expect("materialize spritesheet action");
    ImportExecuteRequest::new(
        action,
        analyze_request.source_path(),
        output_dir.to_string_lossy(),
        analyze_request.asset_root(),
    )
    .unwrap()
}

fn read_atlas(path: &str) -> StoredTextureAtlas {
    let bytes = fs::read(path).expect("read atlas cache");
    acacia_binary::from_value(
        acacia_binary::binary_value::decode(&bytes).expect("decode atlas AVAL"),
    )
    .expect("parse atlas value")
}

fn read_sprite(path: &str) -> StoredSprite {
    let bytes = fs::read(path).expect("read sprite cache");
    acacia_binary::from_value(
        acacia_binary::binary_value::decode(&bytes).expect("decode sprite AVAL"),
    )
    .expect("parse sprite value")
}

#[test]
fn texturepacker_array_variant_emits_one_sprite_per_frame() {
    let asset_dir = temp_dir("tp-array");
    let image_path = asset_dir.join("sheet.png");
    write_solid_png(&image_path, 32, 16, [200, 100, 50, 255]);

    let json_path = asset_dir.join("sheet.json");
    fs::write(
        &json_path,
        r#"
{
  "frames": [
    {
      "filename": "char/idle_0.png",
      "frame": {"x": 0, "y": 0, "w": 16, "h": 16},
      "trimmed": false,
      "spriteSourceSize": {"x": 0, "y": 0, "w": 16, "h": 16},
      "sourceSize": {"w": 16, "h": 16},
      "pivot": {"x": 0.5, "y": 0.5}
    },
    {
      "filename": "char/idle_1.png",
      "frame": {"x": 16, "y": 0, "w": 16, "h": 16}
    }
  ],
  "meta": {"image": "sheet.png", "size": {"w": 32, "h": 16}}
}
"#,
    )
    .expect("write json");

    let descriptor = asset_dir.join("sheet.spritesheet");
    fs::write(
        &descriptor,
        r#"
[sheet]
image = "sheet.png"
metadata = "sheet.json"
"#,
    )
    .expect("write descriptor");

    let result = run(&asset_dir, &descriptor);

    // 1 texture + 2 sprites + 1 atlas = 4 outputs.
    assert_eq!(result.outputs.len(), 4, "{:#?}", result.outputs);

    let atlas_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TextureAtlas")
        .expect("atlas output");
    let atlas = read_atlas(&atlas_output.output_path);
    assert_eq!(atlas.sprites.len(), 2);
    assert_eq!(atlas.width, 32);
    assert_eq!(atlas.height, 16);

    fs::remove_dir_all(&asset_dir).ok();
}

#[test]
fn texturepacker_hash_variant_produces_matching_sprite_count() {
    let asset_dir = temp_dir("tp-hash");
    let image_path = asset_dir.join("sheet.png");
    write_solid_png(&image_path, 32, 16, [255, 255, 255, 255]);

    let json_path = asset_dir.join("sheet.json");
    fs::write(
        &json_path,
        r#"
{
  "frames": {
    "a.png": {"frame": {"x": 0, "y": 0, "w": 16, "h": 16}},
    "b.png": {"frame": {"x": 16, "y": 0, "w": 16, "h": 16}}
  },
  "meta": {"image": "sheet.png", "size": {"w": 32, "h": 16}}
}
"#,
    )
    .expect("write json");

    let descriptor = asset_dir.join("sheet.spritesheet");
    fs::write(
        &descriptor,
        r#"
[sheet]
image = "sheet.png"
metadata = "sheet.json"
format = "auto"
"#,
    )
    .expect("write descriptor");

    let result = run(&asset_dir, &descriptor);
    let atlas = read_atlas(
        &result
            .outputs
            .iter()
            .find(|o| o.type_name == "TextureAtlas")
            .expect("atlas output")
            .output_path,
    );
    assert_eq!(atlas.sprites.len(), 2);

    fs::remove_dir_all(&asset_dir).ok();
}

#[test]
fn preserves_trim_rect_from_sprite_source_size() {
    let asset_dir = temp_dir("trim");
    let image_path = asset_dir.join("sheet.png");
    write_solid_png(&image_path, 32, 16, [255, 255, 255, 255]);
    let json_path = asset_dir.join("sheet.json");
    fs::write(
        &json_path,
        r#"
{
  "frames": [
    {
      "filename": "trimmed.png",
      "frame": {"x": 4, "y": 2, "w": 8, "h": 6},
      "trimmed": true,
      "spriteSourceSize": {"x": 4, "y": 2, "w": 8, "h": 6},
      "sourceSize": {"w": 16, "h": 16}
    }
  ]
}
"#,
    )
    .expect("write json");
    let descriptor = asset_dir.join("sheet.spritesheet");
    fs::write(
        &descriptor,
        r#"
[sheet]
image = "sheet.png"
metadata = "sheet.json"
"#,
    )
    .expect("write descriptor");

    let result = run(&asset_dir, &descriptor);
    let sprite_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "Sprite")
        .expect("sprite output");
    let sprite = read_sprite(&sprite_output.output_path);
    let trim = sprite.trim_rect.expect("trim_rect must be set");
    assert!((trim.min.x - 4.0).abs() < 1e-6);
    assert!((trim.min.y - 2.0).abs() < 1e-6);
    assert!((trim.max.x - 12.0).abs() < 1e-6);
    assert!((trim.max.y - 8.0).abs() < 1e-6);

    fs::remove_dir_all(&asset_dir).ok();
}

#[test]
fn no_op_reimport_is_silent_when_nothing_changed() {
    let asset_dir = temp_dir("noop");
    let cache_dir = temp_dir("noop-cache");
    let image_path = asset_dir.join("sheet.png");
    write_solid_png(&image_path, 32, 16, [128, 128, 128, 255]);
    fs::write(
        asset_dir.join("sheet.json"),
        r#"{"frames": [{"filename": "a.png", "frame": {"x": 0, "y": 0, "w": 16, "h": 16}}]}"#,
    )
    .expect("metadata");
    fs::write(
        asset_dir.join("sheet.spritesheet"),
        r#"[sheet]
image = "sheet.png"
metadata = "sheet.json"
"#,
    )
    .expect("descriptor");

    let registry = support::importer_registry(
        ImportTarget::default(),
        &["acacia-render", "acacia-render2d"],
    );
    let mut pipeline = registry.into_pipeline(
        asset_dir
            .parent()
            .expect("asset directory has project root"),
    );
    pipeline.import_all().expect("first run");
    let stale = pipeline.stale_assets().expect("stale check");
    assert!(
        stale.is_empty(),
        ".spritesheet should not be stale after a no-op reimport: {stale:?}"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn registers_image_and_metadata_as_input_files() {
    let asset_dir = temp_dir("inputs");
    let image_path = asset_dir.join("sheet.png");
    write_solid_png(&image_path, 16, 16, [255, 255, 255, 255]);
    let json_path = asset_dir.join("sheet.json");
    fs::write(
        &json_path,
        r#"{"frames": [{"filename": "a.png", "frame": {"x": 0, "y": 0, "w": 16, "h": 16}}]}"#,
    )
    .expect("write json");
    let descriptor = asset_dir.join("sheet.spritesheet");
    fs::write(
        &descriptor,
        r#"[sheet]
image = "sheet.png"
metadata = "sheet.json"
"#,
    )
    .expect("write descriptor");

    let cache_dir = temp_dir("inputs-cache");
    let asset_id = AssetId::new();
    let source_key = AssetKey::project("assets/sheet.spritesheet").unwrap();
    let registry = support::importer_registry(ImportTarget::default(), &["acacia-render2d"]);
    let settings = registry
        .resolve_by_id("sprite-sheet")
        .expect("sprite-sheet importer in worker catalog")
        .settings_schema()
        .defaults();
    let analyze_request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        descriptor.to_string_lossy(),
        asset_dir.to_string_lossy(),
        settings,
        ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap();
    let analysis = registry
        .analyze("sprite-sheet", &analyze_request)
        .expect("analyze spritesheet");
    let ctx = materialized_request(&registry, &analyze_request, &cache_dir);
    let _ = registry
        .execute("sprite-sheet", &ctx)
        .expect("import should succeed");

    // Both image and metadata files must be recorded so editing them forces
    // reimport.
    assert!(
        analysis.source_inputs().iter().any(|p| p == &image_path),
        "image path missing from source_inputs: {:?}",
        analysis.source_inputs()
    );
    assert!(
        analysis.source_inputs().iter().any(|p| p == &json_path),
        "metadata path missing from source_inputs: {:?}",
        analysis.source_inputs()
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
