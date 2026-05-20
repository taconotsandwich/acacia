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
use acacia_core::AssetId;
use acacia_import::ImporterRegistry;
use acacia_loader::{AssetLoader, Handle, LoadContext};
use acacia_sprite::sprite_asset::{
    SpriteAnimation, StoredSprite, StoredSpriteAnimation, StoredTextureAtlas,
};
use acacia_sprite::{
    AnimatedSpritePlayer, SpriteAnimationLoader, SpriteLoader, TextureAtlasLoader,
};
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

    // End-to-end exercise: take the imported variable-duration animation
    // (from the .aseprite source) and drive an AnimatedSpritePlayer through
    // it. Proves StoredSpriteAnimation::frame_durations survives the full
    // importer -> loader -> animator path and lands on the correct frames at
    // boundary timestamps, not just that the cache files parse.
    exercise_variable_duration_animation(&profile_cache)?;

    println!("ok");
    Ok(())
}

/// Walk the cache directory, find a `.sprite-anim` whose stored form has a
/// non-uniform `frame_durations` array (the .aseprite walk tag's signature),
/// load it, drive an `AnimatedSpritePlayer` through it, and assert
/// frame-boundary correctness.
fn exercise_variable_duration_animation(cache_dir: &Path) -> Result<(), Box<dyn Error>> {
    let mut candidate: Option<Vec<u8>> = None;
    for entry in fs::read_dir(cache_dir)? {
        let path = entry?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("sprite-anim") {
            continue;
        }
        let bytes = fs::read(&path)?;
        let stored: StoredSpriteAnimation = toml::from_str(std::str::from_utf8(&bytes)?)?;
        if stored
            .frame_durations
            .as_ref()
            .is_some_and(|d| d.len() >= 2 && d.windows(2).any(|w| (w[0] - w[1]).abs() > 1e-6))
        {
            candidate = Some(bytes);
            break;
        }
    }
    let bytes = candidate.ok_or(
        "expected at least one imported animation to carry a non-uniform frame_durations array (from walk.aseprite)",
    )?;

    let mut ctx = LoadContext::new(AssetId::new());
    let anim = SpriteAnimationLoader.load(&bytes, &mut ctx)?;
    assert!(
        !anim.frame_offsets.is_empty(),
        "loader must convert frame_durations into cumulative frame_offsets"
    );
    assert_eq!(
        anim.frame_offsets.len(),
        anim.frames.len() + 1,
        "frame_offsets length must be frames.len() + 1 (start of each frame + total)"
    );

    // Wrap in a loaded Handle so the player resolves it.
    let handle = Handle::<SpriteAnimation>::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(anim.clone()));
    let mut player = AnimatedSpritePlayer::new(handle);

    // Expected boundaries from durations [0.1, 0.2, 0.05]:
    //   frame 0 spans [0.00, 0.10)
    //   frame 1 spans [0.10, 0.30)
    //   frame 2 spans [0.30, 0.35)
    // Then Loop wraps around at 0.35.
    let cases: &[(f32, usize)] = &[
        (0.00, 0),
        (0.05, 0),
        (0.11, 1),
        (0.29, 1),
        (0.30, 2),
        (0.34, 2),
        // 0.36 wraps via Loop to t=0.01 -> frame 0.
        (0.36, 0),
        // 0.46 wraps via Loop to t=0.11 -> frame 1.
        (0.46, 1),
    ];
    for (t, expected) in cases {
        player.seek(*t);
        assert_eq!(
            player.current_frame(),
            Some(*expected),
            "at t={t} expected frame {expected}, got {:?}",
            player.current_frame()
        );
    }
    assert!(
        player.current_sprite().is_some(),
        "current_sprite must resolve to a handle when frames exist"
    );
    let total = anim.total_duration();
    assert!(
        (total - 0.35).abs() < 1e-5,
        "total duration must be the sum of per-frame durations, got {total}"
    );

    println!(
        "animator: variable-duration walk ({} frames, total {:.3}s) resolves boundaries correctly",
        anim.frames.len(),
        total
    );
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

    // 4x4 RGBA Aseprite with three frames at non-uniform durations
    // (100ms/200ms/50ms) tagged as "walk". Drives the variable-duration
    // path of the new aseprite importer + the StoredSpriteAnimation
    // frame_durations field.
    write_if_changed(
        &assets.join("aseprite/walk.aseprite"),
        &build_walk_aseprite(),
    )?;

    // TexturePacker-style sprite sheet: a 32x16 PNG split into two 16x16
    // frames with sibling JSON metadata, referenced through a .spritesheet
    // TOML descriptor that the new SpriteSheetImporter consumes.
    fs::create_dir_all(assets.join("sheets"))?;
    write_png_if_missing(&assets.join("sheets/buttons.png"), 32, 16, |x, _| {
        if x < 16 {
            [120, 200, 120, 255]
        } else {
            [200, 120, 120, 255]
        }
    })?;
    write_sidecar_if_missing(
        &assets.join("sheets/buttons.json"),
        r#"{
  "frames": [
    {
      "filename": "ok.png",
      "frame": {"x": 0, "y": 0, "w": 16, "h": 16},
      "trimmed": false,
      "spriteSourceSize": {"x": 0, "y": 0, "w": 16, "h": 16},
      "sourceSize": {"w": 16, "h": 16},
      "pivot": {"x": 0.5, "y": 1.0}
    },
    {
      "filename": "cancel.png",
      "frame": {"x": 16, "y": 0, "w": 16, "h": 16},
      "trimmed": true,
      "spriteSourceSize": {"x": 2, "y": 3, "w": 12, "h": 10},
      "sourceSize": {"w": 16, "h": 16}
    }
  ],
  "meta": {"image": "buttons.png", "size": {"w": 32, "h": 16}, "format": "RGBA8888"}
}
"#,
    )?;
    write_sidecar_if_missing(
        &assets.join("sheets/buttons.spritesheet"),
        r#"
[sheet]
image = "buttons.png"
metadata = "buttons.json"
pixels_per_unit = 100.0
"#,
    )?;

    Ok(())
}

// ---------------------------------------------------------------------------
// Aseprite fixture
//
// Builds a minimal valid 4x4 RGBA, 3-frame .aseprite file with one "walk"
// tag covering all frames at non-uniform durations (100/200/50 ms). Mirrors
// the byte-level structure documented in the Aseprite file-format spec and
// in this branch's `crates/acacia-import/tests/aseprite_integration.rs`
// fixture builder. Kept self-contained so the sample doesn't need a
// committed binary blob.
// ---------------------------------------------------------------------------

fn build_walk_aseprite() -> Vec<u8> {
    const W: u16 = 4;
    const H: u16 = 4;
    const DURATIONS_MS: &[u16] = &[100, 200, 50];
    const COLORS: &[[u8; 4]] = &[[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];

    let mut out = Vec::new();

    // --- 128-byte header ---------------------------------------------------
    out.extend_from_slice(&0u32.to_le_bytes()); // file size placeholder
    out.extend_from_slice(&0xA5E0u16.to_le_bytes()); // magic
    out.extend_from_slice(&(DURATIONS_MS.len() as u16).to_le_bytes());
    out.extend_from_slice(&W.to_le_bytes());
    out.extend_from_slice(&H.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes()); // color depth = RGBA
    out.extend_from_slice(&0u32.to_le_bytes()); // flags
    out.extend_from_slice(&100u16.to_le_bytes()); // default frame duration
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.push(0); // transparent color index
    out.push(0);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // num colors
    out.push(1); // pixel w
    out.push(1); // pixel h
    out.extend_from_slice(&0i16.to_le_bytes());
    out.extend_from_slice(&0i16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 84]);
    assert_eq!(out.len(), 128);

    // --- frames ------------------------------------------------------------
    for (i, &color) in COLORS.iter().enumerate() {
        let frame_start = out.len();
        out.extend_from_slice(&0u32.to_le_bytes()); // frame size placeholder
        out.extend_from_slice(&0xF1FAu16.to_le_bytes()); // magic
        out.extend_from_slice(&0u16.to_le_bytes()); // old chunk count
        out.extend_from_slice(&DURATIONS_MS[i].to_le_bytes());
        out.extend_from_slice(&[0u8; 2]); // placeholder
        let chunk_count: u32 = if i == 0 { 3 } else { 1 }; // frame 0: layer+cel+tags
        out.extend_from_slice(&chunk_count.to_le_bytes());
        if i == 0 {
            push_layer_chunk(&mut out, "Layer 1");
        }
        push_cel_chunk(&mut out, W, H, color);
        if i == 0 {
            push_tags_chunk(&mut out, "walk", 0, (COLORS.len() - 1) as u16);
        }
        let frame_len = (out.len() - frame_start) as u32;
        out[frame_start..frame_start + 4].copy_from_slice(&frame_len.to_le_bytes());
    }

    let total = out.len() as u32;
    out[0..4].copy_from_slice(&total.to_le_bytes());
    out
}

fn push_chunk_header(out: &mut Vec<u8>, chunk_type: u16, payload_len: usize) {
    out.extend_from_slice(&((6 + payload_len) as u32).to_le_bytes());
    out.extend_from_slice(&chunk_type.to_le_bytes());
}

fn push_string(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u16).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn push_layer_chunk(out: &mut Vec<u8>, name: &str) {
    let mut p = Vec::new();
    p.extend_from_slice(&1u16.to_le_bytes()); // flags = VISIBLE
    p.extend_from_slice(&0u16.to_le_bytes()); // type = Image
    p.extend_from_slice(&0u16.to_le_bytes()); // child level
    p.extend_from_slice(&0u16.to_le_bytes()); // default w
    p.extend_from_slice(&0u16.to_le_bytes()); // default h
    p.extend_from_slice(&0u16.to_le_bytes()); // blend = Normal
    p.push(255); // opacity
    p.push(0);
    p.extend_from_slice(&0u16.to_le_bytes());
    push_string(&mut p, name);
    push_chunk_header(out, 0x2004, p.len());
    out.extend_from_slice(&p);
}

fn push_cel_chunk(out: &mut Vec<u8>, w: u16, h: u16, color: [u8; 4]) {
    let mut p = Vec::new();
    p.extend_from_slice(&0u16.to_le_bytes()); // layer index
    p.extend_from_slice(&0i16.to_le_bytes()); // x
    p.extend_from_slice(&0i16.to_le_bytes()); // y
    p.push(255); // opacity
    p.extend_from_slice(&0u16.to_le_bytes()); // cel type = raw
    p.extend_from_slice(&[0u8; 7]); // reserved
    p.extend_from_slice(&w.to_le_bytes());
    p.extend_from_slice(&h.to_le_bytes());
    for _ in 0..(w as usize * h as usize) {
        p.extend_from_slice(&color);
    }
    push_chunk_header(out, 0x2005, p.len());
    out.extend_from_slice(&p);
}

fn push_tags_chunk(out: &mut Vec<u8>, name: &str, from: u16, to: u16) {
    let mut p = Vec::new();
    p.extend_from_slice(&1u16.to_le_bytes()); // num tags
    p.extend_from_slice(&[0u8; 8]); // reserved
    p.extend_from_slice(&from.to_le_bytes());
    p.extend_from_slice(&to.to_le_bytes());
    p.push(0); // animation direction = Forward
    p.extend_from_slice(&0u16.to_le_bytes()); // repeat
    p.extend_from_slice(&[0u8; 6]); // reserved
    p.extend_from_slice(&0u32.to_le_bytes()); // color
    push_string(&mut p, name);
    push_chunk_header(out, 0x2018, p.len());
    out.extend_from_slice(&p);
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
