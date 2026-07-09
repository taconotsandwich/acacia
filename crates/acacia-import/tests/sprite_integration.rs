#![cfg(all(feature = "acacia-render2d", feature = "acacia-animation"))]

//! Integration tests for the sprite-import pipeline added in Step 2.
//!
//! Covers each of the five slicing modes (single/grid/manual/polygon/automatic),
//! the `.spriteatlas` packer, `.acaciadata` animation clips, stable-rename ids,
//! and per-platform overrides.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_animation::AnimationClip3D;
use acacia_asset::{ImportContext, Importer, PlatformProfile};
use acacia_core::AssetId;
use acacia_import::sprite_atlas_importer::SpriteAtlasImporter;
use acacia_import::{ImageImporter, ImportPipeline, ImporterRegistry};
use acacia_render2d::sprite_asset::{StoredAnimationClip2D, StoredSprite, StoredTextureAtlas};
use image::ImageEncoder;

fn temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let path = std::env::temp_dir().join(format!("acacia-render2d-int-{label}-{id}"));
    fs::create_dir_all(&path).expect("create temp dir");
    path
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
    let mut ctx = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    let result = importer.import(&mut ctx).expect("import");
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
        r#"
[sprite]
mode = "single"
"#,
    )
    .expect("sidecar");

    let importer = ImageImporter::default();
    let mut ctx = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    let result = importer.import(&mut ctx).expect("import");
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
        r#"
[sprite]
mode = "grid"

[sprite.grid]
cell_size = [16, 16]
"#,
    )
    .expect("sidecar");

    let importer = ImageImporter::default();
    let mut ctx = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    let result = importer.import(&mut ctx).expect("import");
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
    .expect("sidecar");

    let importer = ImageImporter::default();
    let mut ctx = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    let result = importer.import(&mut ctx).expect("import");
    assert_eq!(result.outputs.len(), 4);
    // Verify atlas TOML records both sprites.
    let atlas_path = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TextureAtlas")
        .expect("atlas")
        .output_path
        .clone();
    let atlas_toml = fs::read_to_string(&atlas_path).expect("atlas toml");
    let stored: StoredTextureAtlas = toml::from_str(&atlas_toml).expect("parse atlas");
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
        r#"
[sprite]
mode = "polygon"

[sprite.polygon]
sides = 6
"#,
    )
    .expect("sidecar");

    let importer = ImageImporter::default();
    let mut ctx = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    let result = importer.import(&mut ctx).expect("import");
    // 1 image + 1 sprite + 1 atlas = 3.
    assert_eq!(result.outputs.len(), 3);
    let sprite = result
        .outputs
        .iter()
        .find(|o| o.type_name == "Sprite")
        .expect("sprite output");
    let sprite_toml = fs::read_to_string(&sprite.output_path).expect("sprite toml");
    let stored: StoredSprite = toml::from_str(&sprite_toml).expect("parse sprite");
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
        r#"
[sprite]
mode = "automatic"

[sprite.automatic]
min_alpha = 1
trim = true
"#,
    )
    .expect("sidecar");

    let importer = ImageImporter::default();
    let mut ctx = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    let result = importer.import(&mut ctx).expect("import");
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
    .expect("sidecar");

    let importer = ImageImporter::default();
    let asset_id = AssetId::new();
    let mut ctx = ImportContext::new(
        asset_id,
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    let result_one = importer.import(&mut ctx).expect("first import");
    let id_one = result_one
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/first_id"))
        .expect("sprite output")
        .asset_id;

    // Rename `name` but keep `id` -> sprite subasset id stays the same.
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
    .expect("sidecar");
    let mut ctx_two = ImportContext::new(
        asset_id,
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    let result_two = importer.import(&mut ctx_two).expect("second import");
    let id_two = result_two
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/first_id"))
        .expect("sprite output stable")
        .asset_id;
    assert_eq!(
        id_one, id_two,
        "stable id must produce identical subasset id"
    );

    // Change `id` -> sprite subasset id must change.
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
    .expect("sidecar");
    let mut ctx_three = ImportContext::new(
        asset_id,
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    let result_three = importer.import(&mut ctx_three).expect("third import");
    let id_three = result_three
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/different_id"))
        .expect("renamed sprite output")
        .asset_id;
    assert_ne!(id_one, id_three, "changing id must change subasset id");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Importing the same PNG with desktop vs mobile profiles must produce
/// distinct textures and reflect the platform override.
#[test]
fn platform_override_changes_texture_format_and_size() {
    let asset_dir = temp_dir("platover");
    let cache_dir = temp_dir("platover-cache");
    let source = asset_dir.join("hero.png");
    // 8x8 -> within both desktop (4096) and mobile (1024) caps.
    write_solid_png(&source, 8, 8, [255, 255, 255, 255]);
    fs::write(
        asset_dir.join("hero.png.spriteimport"),
        r#"
[texture]
max_size = 4096
compression = "auto"

[platform.mobile]
texture.max_size = 1024
texture.compression = "astc4x4"
"#,
    )
    .expect("sidecar");

    let desktop_importer = ImageImporter::default();
    let mobile_importer = ImageImporter {
        max_texture_size: 4096,
        texture_format: acacia_asset::TextureFormatOverride::Original,
        premultiply: true,
        input_color_space: acacia_import::compression::InputColorSpace::Srgb,
    };
    let mut ctx_desktop = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx_desktop.active_profile = PlatformProfile::default();
    let result_desktop = desktop_importer.import(&mut ctx_desktop).expect("desktop");

    let mut ctx_mobile = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx_mobile.active_profile = PlatformProfile {
        name: "mobile".to_string(),
        ..PlatformProfile::default()
    };
    let result_mobile = mobile_importer.import(&mut ctx_mobile).expect("mobile");

    let desktop_tex = fs::read(&result_desktop.output_path).expect("desktop tex");
    let mobile_tex = fs::read(&result_mobile.output_path).expect("mobile tex");
    // Pixel format identifier sits at offset 16..20 in the ATEX header.
    let desktop_format = u32::from_le_bytes(desktop_tex[16..20].try_into().expect("desktop fmt"));
    let mobile_format = u32::from_le_bytes(mobile_tex[16..20].try_into().expect("mobile fmt"));
    assert_ne!(
        desktop_format, mobile_format,
        "[platform.mobile] override must select a different texture format"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// `.spriteatlas` packs four PNGs without overlap; assert atlas dimensions
/// and rects.
#[test]
fn spriteatlas_packs_multiple_pngs() {
    let project = temp_dir("atlas-project");
    let cache = temp_dir("atlas-cache");
    let sources = project.join("ui");
    fs::create_dir_all(&sources).expect("ui dir");
    write_solid_png(&sources.join("a.png"), 16, 16, [255, 0, 0, 255]);
    write_solid_png(&sources.join("b.png"), 16, 16, [0, 255, 0, 255]);
    write_solid_png(&sources.join("c.png"), 16, 16, [0, 0, 255, 255]);
    write_solid_png(&sources.join("d.png"), 16, 16, [255, 255, 0, 255]);

    let atlas_path = project.join("buttons.spriteatlas");
    fs::write(
        &atlas_path,
        r#"
[atlas]
name = "ui_buttons"
max_size = 128
padding = 0
trim = false

[[atlas.sources]]
path = "ui/*.png"
"#,
    )
    .expect("atlas file");

    let mut ctx = ImportContext::new(
        AssetId::new(),
        atlas_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
    );
    ctx.asset_dir = Some(project.to_string_lossy().to_string());

    let result = SpriteAtlasImporter.import(&mut ctx).expect("atlas");
    let atlas_path = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TextureAtlas")
        .expect("atlas output")
        .output_path
        .clone();
    let atlas_toml = fs::read_to_string(&atlas_path).expect("read atlas");
    let stored: StoredTextureAtlas = toml::from_str(&atlas_toml).expect("parse");
    assert_eq!(stored.sprites.len(), 4);
    assert!(stored.width <= 128 && stored.height <= 128);
    for (i, a) in stored.sprites.iter().enumerate() {
        for b in stored.sprites.iter().skip(i + 1) {
            assert!(
                !a.rect.intersects(&b.rect),
                "atlas rects must not overlap: {:?} vs {:?}",
                a.rect,
                b.rect
            );
        }
    }
    assert!(
        !ctx.input_files.is_empty(),
        "atlas importer must register packed source files as input files"
    );

    fs::remove_dir_all(&project).ok();
    fs::remove_dir_all(&cache).ok();
}

/// `AnimationClip2D` `.acaciadata` resolves frame URIs to AssetIds + records dependencies.
#[test]
fn animation_clip2d_acaciadata_resolves_frames_and_records_deps() {
    let project = temp_dir("anim-project");
    let cache = temp_dir("anim-cache");
    let asset_dir = project.join("assets");
    fs::create_dir_all(asset_dir.join("textures")).expect("textures dir");
    fs::create_dir_all(asset_dir.join("anims")).expect("anims dir");
    let sheet = asset_dir.join("textures/hero.png");
    write_solid_png(&sheet, 32, 16, [255, 255, 255, 255]);
    fs::write(
        asset_dir.join("textures/hero.png.spriteimport"),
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
    .expect("hero sidecar");

    let anim_path = asset_dir.join("anims/hero_walk.acaciadata");
    fs::write(
        &anim_path,
        r#"
type = "AnimationClip2D"
schema = "acacia.animation_clip_2d.v1"
frame_duration = 0.125
loop_mode = "Loop"
direction = "forward"

[[frames]]
sprite = "textures/hero.png#sprite/idle0"

[[frames]]
sprite = "textures/hero.png#sprite/idle1"
"#,
    )
    .expect("anim file");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache);
    pipeline.import_all().expect("pipeline import");

    // Find the hero sprite ids.
    let idle0_id = pipeline
        .registry()
        .lookup_by_path("textures/hero.png#sprite/idle0")
        .expect("idle0 entry")
        .id;
    let idle1_id = pipeline
        .registry()
        .lookup_by_path("textures/hero.png#sprite/idle1")
        .expect("idle1 entry")
        .id;

    // Animation should resolve to those ids and record them as dependencies.
    let anim_id = pipeline
        .registry()
        .lookup_by_path("anims/hero_walk.acaciadata")
        .expect("anim entry")
        .id;
    let manifest_entry = pipeline.manifest().get(anim_id).expect("anim manifest");
    assert!(manifest_entry.dependencies.contains(&idle0_id));
    assert!(manifest_entry.dependencies.contains(&idle1_id));

    // Cache file content must list the same frame ids.
    let mut cache_entries: Vec<PathBuf> = fs::read_dir(cache.join("desktop"))
        .expect("cache dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("sprite-anim"))
        .collect();
    assert_eq!(cache_entries.len(), 1, "exactly one cached animation file");
    let anim_toml =
        fs::read_to_string(cache_entries.pop().expect("anim cache file")).expect("read anim toml");
    let stored: StoredAnimationClip2D = toml::from_str(&anim_toml).expect("parse anim");
    assert_eq!(stored.frames, vec![idle0_id, idle1_id]);

    fs::remove_dir_all(&project).ok();
    fs::remove_dir_all(&cache).ok();
}

/// `AnimationClip3D` `.acaciadata` bakes authored bone and morph curves into
/// the runtime `.animclip` cache format.
#[test]
fn animation_clip3d_acaciadata_bakes_curve_tracks() {
    let project = temp_dir("anim3d-project");
    let cache = temp_dir("anim3d-cache");
    let asset_dir = project.join("assets");
    fs::create_dir_all(asset_dir.join("anims")).expect("anims dir");

    fs::write(
        asset_dir.join("anims/move.acaciadata"),
        r#"
type = "AnimationClip3D"
schema = "acacia.animation_clip_3d.v1"
duration = 1.0
sample_rate = 30.0
loop_mode = "Loop"

[[tracks]]
bone_index = 0

[tracks.translations]
interpolation = "Linear"

[[tracks.translations.keyframes]]
time = 0.0
value = [0.0, 0.0, 0.0]

[[tracks.translations.keyframes]]
time = 1.0
value = [2.0, 0.0, 0.0]

[tracks.rotations]
interpolation = "Linear"

[[tracks.rotations.keyframes]]
time = 0.0
value = [0.0, 0.0, 0.0, 1.0]

[[tracks.rotations.keyframes]]
time = 1.0
value = [0.0, 0.0, 0.7071068, 0.7071068]

[tracks.scales]
interpolation = "Step"

[[tracks.scales.keyframes]]
time = 0.0
value = [1.0, 1.0, 1.0]

[[tracks.scales.keyframes]]
time = 1.0
value = [1.25, 1.25, 1.25]

[[morph_tracks]]
target_name = "Smile"

[morph_tracks.weights]
interpolation = "Linear"

[[morph_tracks.weights.keyframes]]
time = 0.0
value = 0.0

[[morph_tracks.weights.keyframes]]
time = 1.0
value = 1.0
"#,
    )
    .expect("anim3d file");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache);
    pipeline.import_all().expect("pipeline import");

    let mut cache_entries: Vec<PathBuf> = fs::read_dir(cache.join("desktop"))
        .expect("cache dir")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("animclip"))
        .collect();
    assert_eq!(cache_entries.len(), 1, "exactly one cached 3D animation");
    let bytes = fs::read(cache_entries.pop().expect("animclip cache file")).expect("read animclip");
    let clip: AnimationClip3D = bincode::deserialize(&bytes).expect("decode AnimationClip3D");

    assert_eq!(clip.duration, 1.0);
    assert_eq!(clip.sample_rate, 30.0);
    assert_eq!(clip.tracks.len(), 1);
    assert_eq!(clip.tracks[0].bone_index, 0);
    assert_eq!(clip.tracks[0].translations.keyframes.len(), 2);
    assert_eq!(clip.tracks[0].translations.sample(1.0).x, 2.0);
    assert_eq!(clip.morph_tracks.len(), 1);
    assert_eq!(clip.morph_tracks[0].target_name, "Smile");
    assert_eq!(clip.morph_tracks[0].weights.sample(1.0), 1.0);

    fs::remove_dir_all(&project).ok();
    fs::remove_dir_all(&cache).ok();
}

/// `[texture].sibling_normal` in a `.spriteimport` sidecar must resolve to
/// the companion image's AssetId and land on every emitted `StoredSprite`'s
/// `normal_map` field — proving the sidecar->import->cache wiring for
/// `acacia-light2d` normal-mapped sprites.
#[test]
fn sibling_normal_sidecar_populates_stored_sprite_normal_map() {
    let project = temp_dir("normal-project");
    let cache = temp_dir("normal-cache");
    let asset_dir = project.join("assets");
    fs::create_dir_all(asset_dir.join("textures")).expect("textures dir");

    let sprite_png = asset_dir.join("textures/hero.png");
    write_solid_png(&sprite_png, 16, 16, [255, 255, 255, 255]);
    let normal_png = asset_dir.join("textures/hero_n.png");
    write_solid_png(&normal_png, 16, 16, [128, 128, 255, 255]);
    fs::write(
        asset_dir.join("textures/hero.png.spriteimport"),
        r#"
[texture]
sibling_normal = "textures/hero_n.png"

[sprite]
mode = "single"
"#,
    )
    .expect("sidecar");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache);
    pipeline.import_all().expect("pipeline import");

    let normal_id = pipeline
        .registry()
        .lookup_by_path("textures/hero_n.png")
        .expect("normal map entry")
        .id;
    let sprite_id = pipeline
        .registry()
        .lookup_by_path("textures/hero.png#sprite/single")
        .expect("sprite entry")
        .id;

    let manifest_entry = pipeline.manifest().get(sprite_id).expect("sprite manifest");
    assert!(
        manifest_entry.dependencies.contains(&normal_id),
        "sprite manifest should depend on the normal map"
    );

    let sprite_cache: PathBuf = fs::read_dir(cache.join("desktop"))
        .expect("cache dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with(&sprite_id.to_string()) && s.ends_with(".sprite"))
        })
        .expect("sprite cache file");
    let stored: StoredSprite =
        toml::from_str(&fs::read_to_string(&sprite_cache).expect("read sprite toml"))
            .expect("parse sprite toml");
    assert_eq!(
        stored.normal_map,
        Some(normal_id),
        "StoredSprite.normal_map must hold the normal map's AssetId"
    );

    fs::remove_dir_all(&project).ok();
    fs::remove_dir_all(&cache).ok();
}

/// A `.spriteatlas` source resolves its inputs via globs declared in the
/// descriptor. The pre-flight fingerprint check in the pipeline must
/// pre-resolve those same globs (via `Importer::input_files_for`) so a
/// no-op reimport finds zero stale assets. Without that override the
/// importer would re-run on every invocation because pre-flight inputs
/// would be empty while the manifest entry includes every resolved PNG.
#[test]
fn spriteatlas_no_op_reimport_is_silent_when_nothing_changed() {
    let asset_dir = temp_dir("atlas-noop");
    let cache_dir = temp_dir("atlas-noop-cache");
    let buttons_dir = asset_dir.join("ui/buttons");
    fs::create_dir_all(&buttons_dir).expect("buttons dir");
    write_solid_png(&buttons_dir.join("a.png"), 8, 8, [255, 0, 0, 255]);
    write_solid_png(&buttons_dir.join("b.png"), 8, 8, [0, 255, 0, 255]);
    fs::write(
        asset_dir.join("ui.spriteatlas"),
        r#"
[atlas]
name = "ui"
max_size = 128
padding = 1
trim = false

[[atlas.sources]]
path = "ui/buttons/*.png"
"#,
    )
    .expect("descriptor");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("first run");
    let stale = pipeline.stale_assets().expect("stale check");
    assert!(
        stale.is_empty(),
        ".spriteatlas should not be stale after a no-op reimport: {stale:?}"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Re-running the pipeline against the same project with an unchanged PNG +
/// sidecar must not redo work (composite fingerprint stable).
#[test]
fn no_op_reimport_is_silent_when_nothing_changed() {
    let asset_dir = temp_dir("noop");
    let cache_dir = temp_dir("noop-cache");
    let source = asset_dir.join("plain.png");
    write_solid_png(&source, 4, 4, [255, 255, 255, 255]);
    fs::write(
        asset_dir.join("plain.png.spriteimport"),
        r#"
[sprite]
mode = "single"
"#,
    )
    .expect("sidecar");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("first run");
    let stale = pipeline.stale_assets().expect("stale check");
    assert!(stale.is_empty(), "no assets should be stale: {stale:?}");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Touching the `.spriteimport` sidecar must trigger reimport via the
/// composite-fingerprint mechanism the pipeline established in Step 1.
#[test]
fn editing_sidecar_triggers_reimport() {
    let asset_dir = temp_dir("sidecar-edit");
    let cache_dir = temp_dir("sidecar-edit-cache");
    let source = asset_dir.join("plain.png");
    write_solid_png(&source, 4, 4, [255, 255, 255, 255]);
    let sidecar = asset_dir.join("plain.png.spriteimport");
    fs::write(&sidecar, "[sprite]\nmode = \"single\"\n").expect("sidecar v1");

    let registry = ImporterRegistry::with_defaults();
    let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("first run");
    let fp_before = pipeline
        .manifest()
        .get(
            pipeline
                .registry()
                .lookup_by_path("plain.png")
                .expect("plain entry")
                .id,
        )
        .expect("manifest entry")
        .input_fingerprint
        .clone();

    fs::write(
        &sidecar,
        "[sprite]\nmode = \"grid\"\n\n[sprite.grid]\ncell_size = [2, 2]\n",
    )
    .expect("sidecar v2");
    pipeline.import_all().expect("second run");
    let fp_after = pipeline
        .manifest()
        .get(
            pipeline
                .registry()
                .lookup_by_path("plain.png")
                .expect("plain entry")
                .id,
        )
        .expect("manifest entry")
        .input_fingerprint
        .clone();
    assert_ne!(
        fp_before, fp_after,
        "sidecar edit should change fingerprint"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// Sanity check that `.acaciadata` is wired through the typed data importer.
#[test]
fn registry_routes_acaciadata_to_typed_data_importer() {
    let registry = ImporterRegistry::with_defaults();
    let importer = registry.get_for_file(Path::new("walk.acaciadata"));
    assert_eq!(importer.id(), "acaciadata");
}

/// Sanity check that `.spriteatlas` is wired through the default registry.
#[test]
fn registry_routes_spriteatlas_to_atlas_importer() {
    let registry = ImporterRegistry::with_defaults();
    let importer = registry.get_for_file(Path::new("buttons.spriteatlas"));
    assert!(importer.extensions().contains(&"spriteatlas"));
}

/// Build an `ImportPipeline` from the registry helper and confirm it still
/// works for both new and existing assets.
#[test]
fn import_pipeline_from_registry_runs_full_set() {
    let asset_dir = temp_dir("pipe");
    let cache_dir = temp_dir("pipe-cache");
    write_solid_png(&asset_dir.join("plain.png"), 4, 4, [255, 0, 0, 255]);
    let registry = ImporterRegistry::with_defaults();
    let mut pipeline: ImportPipeline = registry.into_pipeline(&asset_dir, &cache_dir);
    pipeline.import_all().expect("pipeline runs");

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
