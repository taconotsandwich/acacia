#![cfg(all(feature = "acacia-rendering2d", feature = "import-worker-fixtures"))]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetKey, ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use image::ImageEncoder;

use crate::{ImportOutcome, ProjectImportService};

fn temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let path = std::env::temp_dir()
        .join(format!("acacia-render2d-spritesheet-int-{label}-{id}"))
        .join("assets");
    fs::create_dir_all(&path).expect("create temp dir");
    path.canonicalize().expect("canonical temp dir")
}

fn write_solid_png(path: &Path, width: u32, height: u32, color: [u8; 4]) {
    let pixels: Vec<u8> = (0..width * height).flat_map(|_| color).collect();
    let mut buffer = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buffer)
        .write_image(&pixels, width, height, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(path, &buffer).expect("write png");
}

fn import_service(asset_dir: &Path, packages: &[&str]) -> ProjectImportService {
    super::fixture_import_service(
        asset_dir
            .parent()
            .expect("asset directory has project root"),
        ImportTarget::default(),
        packages,
    )
}

fn run(asset_dir: &Path, descriptor: &Path) -> ImportOutcome {
    import_service(asset_dir, &["acacia-rendering2d"])
        .import_file(descriptor)
        .expect("spritesheet import should succeed")
}

#[derive(serde::Deserialize)]
struct StoredTextureAtlasOutput {
    width: u32,
    height: u32,
    sprites: Vec<acacia_binary::Value>,
}

#[derive(serde::Deserialize)]
struct StoredSpriteOutput {
    trim_rect: Option<StoredRectOutput>,
}

#[derive(serde::Deserialize)]
struct StoredRectOutput {
    min: [f32; 2],
    max: [f32; 2],
}

fn read_atlas(path: &Path) -> StoredTextureAtlasOutput {
    let bytes = fs::read(path).expect("read atlas object");
    acacia_binary::from_value(
        acacia_binary::binary_value::decode(&bytes).expect("decode atlas AVAL"),
    )
    .expect("parse atlas value")
}

fn read_sprite(path: &Path) -> StoredSpriteOutput {
    let bytes = fs::read(path).expect("read sprite object");
    acacia_binary::from_value(
        acacia_binary::binary_value::decode(&bytes).expect("decode sprite AVAL"),
    )
    .expect("parse sprite value")
}

fn remove_project(asset_dir: &Path) {
    if let Some(project_root) = asset_dir.parent() {
        fs::remove_dir_all(project_root).ok();
    }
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

    let outcome = run(&asset_dir, &descriptor);
    assert_eq!(outcome.artifacts.len(), 4, "{:#?}", outcome.artifacts);

    let atlas_output = outcome
        .artifacts
        .iter()
        .find(|output| output.type_name == "acacia.render2d.textureatlas")
        .expect("atlas output");
    let atlas = read_atlas(&atlas_output.output_path);
    assert_eq!(atlas.sprites.len(), 2);
    assert_eq!(atlas.width, 32);
    assert_eq!(atlas.height, 16);

    remove_project(&asset_dir);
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

    let outcome = run(&asset_dir, &descriptor);
    let atlas = read_atlas(
        &outcome
            .artifacts
            .iter()
            .find(|output| output.type_name == "acacia.render2d.textureatlas")
            .expect("atlas output")
            .output_path,
    );
    assert_eq!(atlas.sprites.len(), 2);

    remove_project(&asset_dir);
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

    let outcome = run(&asset_dir, &descriptor);
    let sprite_output = outcome
        .artifacts
        .iter()
        .find(|output| output.type_name == "acacia.render2d.sprite")
        .expect("sprite output");
    let sprite = read_sprite(&sprite_output.output_path);
    let trim = sprite.trim_rect.expect("trim_rect must be set");
    assert!((trim.min[0] - 4.0).abs() < 1e-6);
    assert!((trim.min[1] - 2.0).abs() < 1e-6);
    assert!((trim.max[0] - 12.0).abs() < 1e-6);
    assert!((trim.max[1] - 8.0).abs() < 1e-6);

    remove_project(&asset_dir);
}

#[test]
fn no_op_reimport_is_silent_when_nothing_changed() {
    let asset_dir = temp_dir("noop");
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
    let import_service = import_service(&asset_dir, &["acacia-rendering", "acacia-rendering2d"]);

    import_service.import_all().expect("first run");
    let stale = import_service.stale_assets().expect("stale check");
    assert!(
        stale.is_empty(),
        ".spritesheet should not be stale after a no-op reimport: {stale:?}"
    );

    drop(import_service);
    remove_project(&asset_dir);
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
    let target = ImportTarget::default();
    let import_service = import_service(&asset_dir, &["acacia-rendering2d"]);

    import_service
        .import_file(&descriptor)
        .expect("import should succeed");

    let project_root = asset_dir
        .parent()
        .expect("asset directory has project root");
    let store = ProjectImportStore::open(project_root).expect("open project import store");
    let manifest = store
        .manifest(&target)
        .expect("spritesheet target manifest");
    let source_key = AssetKey::project("assets/sheet.spritesheet").unwrap();
    let record = manifest
        .get(&source_key)
        .expect("spritesheet import record");
    let inputs = record
        .action
        .source_inputs()
        .iter()
        .map(|input| input.source_key().to_string())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        inputs,
        BTreeSet::from([
            "project://assets/sheet.json".to_string(),
            "project://assets/sheet.png".to_string(),
        ])
    );

    drop(import_service);
    remove_project(&asset_dir);
}
