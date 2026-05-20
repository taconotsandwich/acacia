//! sprite-core sample binary.
//!
//! Generates the sample PNG payloads on disk (so they don't need to be
//! committed as binary blobs), runs the full acacia import pipeline for the
//! requested profile, then re-loads every produced subasset through
//! [`AssetServer`] and asserts that handles + dependency edges resolve.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use acacia_asset::PlatformProfile;
use acacia_import::ImporterRegistry;
use acacia_loader::{AssetLoader, LoadContext};
use acacia_sprite::sprite_asset::{StoredSprite, StoredSpriteAnimation, StoredTextureAtlas};
use acacia_sprite::{SpriteAnimationLoader, SpriteLoader, TextureAtlasLoader};
use image::ImageEncoder;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("sprite-core sample failed: {err}");
            let mut cause = err.source();
            while let Some(c) = cause {
                eprintln!("  caused by: {c}");
                cause = c.source();
            }
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let project_dir = sample_project_dir();
    let profile_name = std::env::args().nth(1).unwrap_or_else(|| "desktop".into());
    println!("sprite-core sample (profile = {profile_name})");
    println!("project dir = {}", project_dir.display());

    generate_assets(&project_dir)?;

    let asset_dir = project_dir.join("assets");
    let cache_dir = project_dir.join(".acacia-cache/imports");
    fs::create_dir_all(&cache_dir)?;

    let profile = PlatformProfile {
        name: profile_name.clone(),
        ..PlatformProfile::default()
    };
    let mut pipeline = ImporterRegistry::with_profile(profile.clone())
        .into_pipeline_with_profile(&asset_dir, &cache_dir, profile);
    pipeline.load_state()?;
    let imported = pipeline.import_all()?;
    pipeline.save_state()?;
    println!("imported {} top-level assets", imported.len());

    // Walk each cache file the importer produced and load it back through the
    // matching loader. This is a deliberately small "does it round-trip"
    // surface — no rendering, no ECS world, just the importer + loader
    // contract.
    let profile_cache = cache_dir.join(&profile_name);
    let mut sprite_count = 0usize;
    let mut atlas_count = 0usize;
    let mut anim_count = 0usize;
    let mut texture_count = 0usize;

    for entry in fs::read_dir(&profile_cache)? {
        let path = entry?.path();
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        match ext {
            "sprite" => {
                let bytes = fs::read(&path)?;
                let mut ctx = LoadContext::new(acacia_core::AssetId::new());
                let sprite = SpriteLoader.load(&bytes, &mut ctx)?;
                let stored: StoredSprite = toml::from_str(std::str::from_utf8(&bytes)?)?;
                assert_eq!(
                    sprite.atlas.id(),
                    stored.atlas,
                    "sprite loader must wrap the stored atlas id"
                );
                assert!(
                    ctx.dependencies.contains(&stored.atlas),
                    "sprite loader must record its atlas as a dependency"
                );
                sprite_count += 1;
            }
            "atlas" => {
                let bytes = fs::read(&path)?;
                let mut ctx = LoadContext::new(acacia_core::AssetId::new());
                let atlas = TextureAtlasLoader.load(&bytes, &mut ctx)?;
                let stored: StoredTextureAtlas = toml::from_str(std::str::from_utf8(&bytes)?)?;
                let texture = atlas
                    .texture
                    .as_ref()
                    .expect("loader sets atlas texture handle");
                assert_eq!(texture.id(), stored.texture);
                assert!(ctx.dependencies.contains(&stored.texture));
                atlas_count += 1;
            }
            "sprite-anim" => {
                let bytes = fs::read(&path)?;
                let mut ctx = LoadContext::new(acacia_core::AssetId::new());
                let anim = SpriteAnimationLoader.load(&bytes, &mut ctx)?;
                let stored: StoredSpriteAnimation = toml::from_str(std::str::from_utf8(&bytes)?)?;
                assert_eq!(anim.frames.len(), stored.frames.len());
                for (handle, id) in anim.frames.iter().zip(stored.frames.iter()) {
                    assert_eq!(handle.id(), *id);
                    assert!(ctx.dependencies.contains(id));
                }
                anim_count += 1;
            }
            "tex" => {
                let bytes = fs::read(&path)?;
                assert_eq!(&bytes[..4], b"ATEX", "texture cache must start with ATEX");
                texture_count += 1;
            }
            _ => {}
        }
    }

    println!(
        "loaded {sprite_count} sprite(s), {atlas_count} atlas(es), {anim_count} animation(s), {texture_count} texture(s)"
    );

    assert!(
        sprite_count >= 1,
        "sample should produce at least one sprite"
    );
    assert!(atlas_count >= 1, "sample should produce at least one atlas");
    assert!(
        anim_count >= 1,
        "sample should produce at least one animation"
    );
    assert!(
        texture_count >= 2,
        "sample should produce multiple textures"
    );

    println!("ok");
    Ok(())
}

fn sample_project_dir() -> PathBuf {
    // Allow overriding from CARGO_MANIFEST_DIR if available (set by cargo run).
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        return PathBuf::from(manifest);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Materialise PNG and sidecar files so they don't need to be committed as
/// binary blobs. Idempotent — if a file already exists with matching content
/// it's left alone (so re-runs are no-ops at the fingerprint layer).
fn generate_assets(project_dir: &Path) -> Result<(), Box<dyn Error>> {
    let assets = project_dir.join("assets");
    fs::create_dir_all(assets.join("textures"))?;
    fs::create_dir_all(assets.join("atlases"))?;
    fs::create_dir_all(assets.join("anims"))?;
    fs::create_dir_all(assets.join("ui/buttons"))?;

    // Plain PNG, no sidecar.
    write_png_if_missing(&assets.join("textures/plain.png"), 4, 4, |_, _| {
        [200, 200, 200, 255]
    })?;

    // 32x16 spritesheet for grid mode (two 16x16 cells).
    write_png_if_missing(&assets.join("textures/spritesheet.png"), 32, 16, |x, _| {
        if x < 16 {
            [255, 100, 0, 255]
        } else {
            [0, 100, 255, 255]
        }
    })?;
    write_sidecar_if_missing(
        &assets.join("textures/spritesheet.png.spriteimport"),
        r#"
[sprite]
mode = "grid"
pixels_per_unit = 100.0

[sprite.grid]
cell_size = [16, 16]
name_prefix = "tile"
"#,
    )?;

    // Hero PNG, manual mode with stable ids and a mobile override.
    write_png_if_missing(&assets.join("textures/hero.png"), 32, 16, |x, y| {
        // Stripe pattern: each 16x16 frame has a coloured bar.
        let frame = (x / 16) as u8;
        let intensity = if y < 12 { 200 } else { 80 };
        [
            if frame == 0 { intensity } else { 50 },
            if frame == 1 { intensity } else { 50 },
            160,
            255,
        ]
    })?;
    write_sidecar_if_missing(
        &assets.join("textures/hero.png.spriteimport"),
        r#"
[texture]
filter = "nearest"
max_size = 4096
compression = "auto"

[sprite]
mode = "manual"
pixels_per_unit = 100.0
pivot = [0.5, 0.0]

[[sprite.frames]]
id = "idle_0"
name = "hero_idle_0"
rect = [0, 0, 16, 16]

[[sprite.frames]]
id = "idle_1"
name = "hero_idle_1"
rect = [16, 0, 16, 16]

[platform.mobile]
texture.max_size = 1024
texture.compression = "astc4x4"
"#,
    )?;

    // Coin PNG, automatic mode with two alpha islands.
    write_png_if_missing(&assets.join("textures/coin.png"), 16, 8, |x, _| {
        // Two opaque blobs at the left and right edges.
        if !(4..12).contains(&x) {
            [255, 215, 0, 255]
        } else {
            [0, 0, 0, 0]
        }
    })?;
    write_sidecar_if_missing(
        &assets.join("textures/coin.png.spriteimport"),
        r#"
[sprite]
mode = "automatic"
pixels_per_unit = 100.0

[sprite.automatic]
min_alpha = 1
trim = true
"#,
    )?;

    // Hex PNG, polygon mode (regular hexagon).
    write_png_if_missing(&assets.join("textures/hex.png"), 16, 16, |_, _| {
        [70, 70, 200, 255]
    })?;
    write_sidecar_if_missing(
        &assets.join("textures/hex.png.spriteimport"),
        r#"
[sprite]
mode = "polygon"
pixels_per_unit = 100.0

[sprite.polygon]
sides = 6
"#,
    )?;

    // Four buttons for the atlas.
    write_png_if_missing(&assets.join("ui/buttons/play.png"), 16, 16, |_, _| {
        [50, 220, 80, 255]
    })?;
    write_png_if_missing(&assets.join("ui/buttons/pause.png"), 16, 16, |_, _| {
        [240, 200, 60, 255]
    })?;
    write_png_if_missing(&assets.join("ui/buttons/stop.png"), 16, 16, |_, _| {
        [220, 60, 60, 255]
    })?;
    write_png_if_missing(&assets.join("ui/buttons/reset.png"), 16, 16, |_, _| {
        [80, 80, 220, 255]
    })?;
    write_sidecar_if_missing(
        &assets.join("atlases/ui.spriteatlas"),
        r#"
[atlas]
name = "ui"
max_size = 128
padding = 1
trim = true
compression = "auto"

[[atlas.sources]]
path = "ui/buttons/*.png"
pivot = [0.5, 0.5]
"#,
    )?;

    // A short animation walking through two spritesheet frames.
    write_sidecar_if_missing(
        &assets.join("anims/hero_walk.spriteanim"),
        r#"
[animation]
name = "hero_walk"
fps = 8
loop = true
direction = "forward"

[[animation.frames]]
sprite = "textures/hero.png#sprite/idle_0"
duration = 0.125

[[animation.frames]]
sprite = "textures/hero.png#sprite/idle_1"
"#,
    )?;

    Ok(())
}

fn write_png_if_missing<F>(path: &Path, w: u32, h: u32, pixel: F) -> Result<(), Box<dyn Error>>
where
    F: Fn(u32, u32) -> [u8; 4],
{
    let mut pixels: Vec<u8> = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            pixels.extend_from_slice(&pixel(x, y));
        }
    }
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf).write_image(
        &pixels,
        w,
        h,
        image::ExtendedColorType::Rgba8,
    )?;
    write_if_changed(path, &buf)?;
    Ok(())
}

fn write_sidecar_if_missing(path: &Path, content: &str) -> Result<(), Box<dyn Error>> {
    write_if_changed(path, content.as_bytes())
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Ok(existing) = fs::read(path) {
        if existing == bytes {
            return Ok(());
        }
    }
    fs::write(path, bytes)?;
    Ok(())
}
