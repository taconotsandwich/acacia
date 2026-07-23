#![cfg(all(feature = "acacia-render2d", feature = "acacia-animation"))]

//! Integration tests for the sprite-import pipeline added in Step 2.
//!
//! Covers each of the five slicing modes (single/grid/manual/polygon/automatic),
//! the `.spriteatlas` packer, `.acaciadata` animation clips, stable-rename ids,
//! and per-platform overrides.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_animation::AnimationClip3D;
use acacia_asset::{
    AssetKey, ImportAnalyzeRequest, ImportExecuteRequest, ImportRole, ImportTarget, Importer,
};
use acacia_core::AssetId;
use acacia_import::sprite_atlas_importer::SpriteAtlasImporter;
use acacia_import::{ImageImporter, ImportPipeline, ImporterRegistry};
use acacia_render2d::sprite_asset::{StoredAnimationClip2D, StoredSprite, StoredTextureAtlas};
use image::ImageEncoder;

fn temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let path = std::env::temp_dir()
        .join(format!("acacia-render2d-int-{label}-{id}"))
        .join("assets");
    fs::create_dir_all(&path).expect("create temp dir");
    path
}

fn execute_request(
    asset_id: AssetId,
    source: &Path,
    output_dir: &Path,
    asset_dir: &Path,
    source_registry_path: &str,
    target: ImportTarget,
) -> ImportExecuteRequest {
    let source_key = AssetKey::project(source_registry_path).unwrap();
    let asset_ids_by_key = BTreeMap::from([(source_key.clone(), asset_id)]);
    let analyze_request = ImportAnalyzeRequest::new(
        asset_id,
        source_key,
        source.to_string_lossy(),
        asset_dir.to_string_lossy(),
        ImageImporter::default().settings_schema().defaults(),
        target,
        asset_ids_by_key,
    )
    .unwrap();
    let analysis = ImageImporter::default()
        .analyze(&analyze_request)
        .expect("analyze image");
    ImportExecuteRequest::from_analysis(&analyze_request, &analysis, output_dir.to_string_lossy())
        .unwrap()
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

/// PNG with no sidecar -> single `Image` output (Step 1 regression guard).
#[test]
fn png_without_sidecar_produces_single_texture_output() {
    let asset_dir = temp_dir("nosidecar");
    let cache_dir = temp_dir("nosidecar-cache");
    let source = asset_dir.join("plain.png");
    write_solid_png(&source, 4, 4, [255, 255, 255, 255]);

    let importer = ImageImporter::default();
    let ctx = execute_request(
        AssetId::new(),
        &source,
        &cache_dir,
        &asset_dir,
        "assets/plain.png",
        ImportTarget::default(),
    );
    let result = importer.execute(&ctx).expect("import");
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "Texture");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// PNG + `single` sidecar -> 1 Image + 1 Sprite + 1 Atlas (= 3 outputs).
#[test]
fn png_with_single_sidecar_emits_one_sprite_and_atlas() {
    let asset_dir = temp_dir("single");
    let cache_dir = temp_dir("single-cache");
    let source = asset_dir.join("plain.png");
    write_solid_png(&source, 8, 8, [200, 50, 50, 255]);
    fs::write(
        asset_dir.join("plain.png.spriteimport"),
        "[sprite]\nmode = \"single\"\n",
    )
    .expect("sprite settings");
    let importer = ImageImporter::default();
    let ctx = execute_request(
        AssetId::new(),
        &source,
        &cache_dir,
        &asset_dir,
        "assets/plain.png",
        ImportTarget::default(),
    );
    let result = importer.execute(&ctx).expect("import");
    assert_eq!(result.outputs.len(), 3);
    let types: Vec<&str> = result
        .outputs
        .iter()
        .map(|o| o.type_name.as_str())
        .collect();
    assert_eq!(types, vec!["Texture", "Sprite", "TextureAtlas"]);

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// PNG + grid sidecar -> 1 Image + N Sprites + 1 Atlas.
#[test]
fn grid_mode_emits_one_sprite_per_cell() {
    let asset_dir = temp_dir("grid");
    let cache_dir = temp_dir("grid-cache");
    let source = asset_dir.join("sheet.png");
    write_solid_png(&source, 32, 16, [255, 255, 255, 255]);
    fs::write(
        asset_dir.join("sheet.png.spriteimport"),
        "[sprite]\nmode = \"grid\"\n\n[sprite.grid]\ncell_size = [16, 16]\n",
    )
    .expect("sprite settings");
    let importer = ImageImporter::default();
    let ctx = execute_request(
        AssetId::new(),
        &source,
        &cache_dir,
        &asset_dir,
        "assets/sheet.png",
        ImportTarget::default(),
    );
    let result = importer.execute(&ctx).expect("import");
    // 1 image + 2 sprites + 1 atlas = 4.
    assert_eq!(result.outputs.len(), 4);
    let sprite_outs: Vec<_> = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "Sprite")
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
    fs::write(
        asset_dir.join("hero.png.spriteimport"),
        r#"
[sprite]
mode = "manual"

[[sprite.frames]]
id = "idle0"
name = "idle_0"
rect = [0, 0, 16, 16]

[[sprite.frames]]
id = "idle1"
name = "idle_1"
rect = [16, 0, 16, 16]
"#,
    )
    .expect("sprite settings");
    let importer = ImageImporter::default();
    let ctx = execute_request(
        AssetId::new(),
        &source,
        &cache_dir,
        &asset_dir,
        "assets/hero.png",
        ImportTarget::default(),
    );
    let result = importer.execute(&ctx).expect("import");
    assert_eq!(result.outputs.len(), 4);
    // Verify the binary atlas records both sprites.
    let atlas_path = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TextureAtlas")
        .expect("atlas")
        .output_path
        .clone();
    let atlas_bytes = fs::read(&atlas_path).expect("atlas cache");
    let stored: StoredTextureAtlas = acacia_binary::from_value(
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
    fs::write(
        asset_dir.join("hex.png.spriteimport"),
        "[sprite]\nmode = \"polygon\"\n\n[sprite.polygon]\nsides = 6\n",
    )
    .expect("sprite settings");
    let importer = ImageImporter::default();
    let ctx = execute_request(
        AssetId::new(),
        &source,
        &cache_dir,
        &asset_dir,
        "assets/hex.png",
        ImportTarget::default(),
    );
    let result = importer.execute(&ctx).expect("import");
    // 1 image + 1 sprite + 1 atlas = 3.
    assert_eq!(result.outputs.len(), 3);
    let sprite = result
        .outputs
        .iter()
        .find(|o| o.type_name == "Sprite")
        .expect("sprite output");
    let sprite_bytes = fs::read(&sprite.output_path).expect("sprite cache");
    let stored: StoredSprite = acacia_binary::from_value(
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
    fs::write(
        asset_dir.join("islands.png.spriteimport"),
        "[sprite]\nmode = \"automatic\"\n\n[sprite.automatic]\nmin_alpha = 1\ntrim = true\n",
    )
    .expect("sprite settings");
    let importer = ImageImporter::default();
    let ctx = execute_request(
        AssetId::new(),
        &source,
        &cache_dir,
        &asset_dir,
        "assets/islands.png",
        ImportTarget::default(),
    );
    let result = importer.execute(&ctx).expect("import");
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
    let sidecar = asset_dir.join("hero.png.spriteimport");
    fs::write(
        &sidecar,
        r#"
[sprite]
mode = "manual"

[[sprite.frames]]
id = "first_id"
name = "name_a"
rect = [0, 0, 8, 8]
"#,
    )
    .expect("sprite settings");

    let importer = ImageImporter::default();
    let asset_id = AssetId::new();
    let ctx = execute_request(
        asset_id,
        &source,
        &cache_dir,
        &asset_dir,
        "assets/hero.png",
        ImportTarget::default(),
    );
    let result_one = importer.execute(&ctx).expect("first import");
    let id_one = result_one
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/first_id.sprite"))
        .expect("sprite output")
        .asset_id;

    fs::write(
        &sidecar,
        r#"
[sprite]
mode = "manual"

[[sprite.frames]]
id = "first_id"
name = "name_b"
rect = [0, 0, 8, 8]
"#,
    )
    .expect("renamed sprite settings");
    let ctx_two = execute_request(
        asset_id,
        &source,
        &cache_dir,
        &asset_dir,
        "assets/hero.png",
        ImportTarget::default(),
    );
    let result_two = importer.execute(&ctx_two).expect("second import");
    let id_two = result_two
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/first_id.sprite"))
        .expect("sprite output stable")
        .asset_id;
    assert_eq!(
        id_one, id_two,
        "stable id must produce identical subasset id"
    );

    fs::write(
        &sidecar,
        r#"
[sprite]
mode = "manual"

[[sprite.frames]]
id = "different_id"
name = "name_b"
rect = [0, 0, 8, 8]
"#,
    )
    .expect("changed sprite id settings");
    let ctx_three = execute_request(
        asset_id,
        &source,
        &cache_dir,
        &asset_dir,
        "assets/hero.png",
        ImportTarget::default(),
    );
    let result_three = importer.execute(&ctx_three).expect("third import");
    let id_three = result_three
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/different_id.sprite"))
        .expect("renamed sprite output")
        .asset_id;
    assert_ne!(id_one, id_three, "changing id must change subasset id");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

include!("sprite_integration/cases_b.rs");
include!("sprite_integration/cases_c.rs");
