#![cfg(feature = "acacia-render2d")]

//! Integration tests for the Aseprite importer.
//!
//! `.aseprite` is a binary format with no widely-available Rust writer, so
//! these tests build minimal valid fixtures from raw bytes (single visible
//! image layer, RGBA mode, one raw-encoded cel per frame, optional tags).
//! The structure mirrors the `asefile` 0.3 parser exactly; bumping that
//! dependency may require keeping this helper in sync.

use std::fs;
use std::path::PathBuf;

use acacia_asset::{ImportContext, Importer, PlatformProfile};
use acacia_core::AssetId;
use acacia_import::aseprite_importer::AsepriteImporter;
use acacia_render2d::sprite_asset::{PlaybackDirection, StoredAnimationClip2D};

// --- fixture builder --------------------------------------------------------

#[derive(Copy, Clone)]
enum AnimDir {
    Forward = 0,
    Reverse = 1,
    PingPong = 2,
}

struct Tag {
    name: &'static str,
    from: u16,
    to: u16,
    direction: AnimDir,
}

struct Fixture<'a> {
    width: u16,
    height: u16,
    frames: &'a [FrameSpec<'a>],
    tags: &'a [Tag],
}

struct FrameSpec<'a> {
    duration_ms: u16,
    /// RGBA8, length must equal `width * height * 4`.
    rgba: &'a [u8],
}

fn build_aseprite(fixture: &Fixture) -> Vec<u8> {
    let mut out = Vec::new();

    // --- header (128 bytes) -------------------------------------------------
    out.extend_from_slice(&0u32.to_le_bytes()); // size placeholder, patched at end
    out.extend_from_slice(&0xA5E0u16.to_le_bytes()); // magic
    out.extend_from_slice(&(fixture.frames.len() as u16).to_le_bytes());
    out.extend_from_slice(&fixture.width.to_le_bytes());
    out.extend_from_slice(&fixture.height.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes()); // color depth: RGBA
    out.extend_from_slice(&0u32.to_le_bytes()); // flags
    out.extend_from_slice(&100u16.to_le_bytes()); // default frame duration (ms)
    out.extend_from_slice(&0u32.to_le_bytes()); // placeholder 1
    out.extend_from_slice(&0u32.to_le_bytes()); // placeholder 2
    out.push(0); // transparent color index
    out.push(0); // ignored
    out.extend_from_slice(&0u16.to_le_bytes()); // ignored
    out.extend_from_slice(&0u16.to_le_bytes()); // num colors
    out.push(1); // pixel width
    out.push(1); // pixel height
    out.extend_from_slice(&0i16.to_le_bytes()); // grid x
    out.extend_from_slice(&0i16.to_le_bytes()); // grid y
    out.extend_from_slice(&0u16.to_le_bytes()); // grid w
    out.extend_from_slice(&0u16.to_le_bytes()); // grid h
    out.extend_from_slice(&[0u8; 84]); // reserved
    debug_assert_eq!(out.len(), 128);

    // --- frames -------------------------------------------------------------
    for (idx, frame) in fixture.frames.iter().enumerate() {
        let frame_start = out.len();
        out.extend_from_slice(&0u32.to_le_bytes()); // frame size placeholder
        out.extend_from_slice(&0xF1FAu16.to_le_bytes()); // frame magic
        out.extend_from_slice(&0u16.to_le_bytes()); // old chunk count (use new field)
        out.extend_from_slice(&frame.duration_ms.to_le_bytes());
        out.extend_from_slice(&[0u8; 2]); // placeholder
                                          // For frame 0 we emit layer + cel (+ optional tags chunk). Subsequent
                                          // frames only need a cel.
        let mut chunk_count: u32 = 1; // cel
        if idx == 0 {
            chunk_count += 1; // layer
            if !fixture.tags.is_empty() {
                chunk_count += 1; // tags
            }
        }
        out.extend_from_slice(&chunk_count.to_le_bytes());

        if idx == 0 {
            push_layer_chunk(&mut out, "Layer 1");
        }
        push_cel_chunk(&mut out, 0, fixture.width, fixture.height, frame.rgba);
        if idx == 0 && !fixture.tags.is_empty() {
            push_tags_chunk(&mut out, fixture.tags);
        }

        let frame_len = (out.len() - frame_start) as u32;
        out[frame_start..frame_start + 4].copy_from_slice(&frame_len.to_le_bytes());
    }

    // Patch the file size in the header.
    let total = out.len() as u32;
    out[0..4].copy_from_slice(&total.to_le_bytes());

    out
}

fn push_chunk_header(out: &mut Vec<u8>, chunk_type: u16, payload_len: usize) {
    let chunk_size = (6 + payload_len) as u32;
    out.extend_from_slice(&chunk_size.to_le_bytes());
    out.extend_from_slice(&chunk_type.to_le_bytes());
}

fn push_layer_chunk(out: &mut Vec<u8>, name: &str) {
    let mut payload = Vec::new();
    payload.extend_from_slice(&1u16.to_le_bytes()); // flags = VISIBLE
    payload.extend_from_slice(&0u16.to_le_bytes()); // layer type = Image
    payload.extend_from_slice(&0u16.to_le_bytes()); // child level
    payload.extend_from_slice(&0u16.to_le_bytes()); // default w
    payload.extend_from_slice(&0u16.to_le_bytes()); // default h
    payload.extend_from_slice(&0u16.to_le_bytes()); // blend mode = Normal
    payload.push(255); // opacity
    payload.push(0); // reserved
    payload.extend_from_slice(&0u16.to_le_bytes()); // reserved
    push_string(&mut payload, name);
    push_chunk_header(out, 0x2004, payload.len());
    out.extend_from_slice(&payload);
}

fn push_cel_chunk(out: &mut Vec<u8>, layer_index: u16, width: u16, height: u16, rgba: &[u8]) {
    let mut payload = Vec::new();
    payload.extend_from_slice(&layer_index.to_le_bytes());
    payload.extend_from_slice(&0i16.to_le_bytes()); // x
    payload.extend_from_slice(&0i16.to_le_bytes()); // y
    payload.push(255); // opacity
    payload.extend_from_slice(&0u16.to_le_bytes()); // cel type = raw
    payload.extend_from_slice(&[0u8; 7]); // reserved
    payload.extend_from_slice(&width.to_le_bytes());
    payload.extend_from_slice(&height.to_le_bytes());
    payload.extend_from_slice(rgba);
    push_chunk_header(out, 0x2005, payload.len());
    out.extend_from_slice(&payload);
}

fn push_tags_chunk(out: &mut Vec<u8>, tags: &[Tag]) {
    let mut payload = Vec::new();
    payload.extend_from_slice(&(tags.len() as u16).to_le_bytes());
    payload.extend_from_slice(&[0u8; 8]); // reserved
    for tag in tags {
        payload.extend_from_slice(&tag.from.to_le_bytes());
        payload.extend_from_slice(&tag.to.to_le_bytes());
        payload.push(tag.direction as u8);
        payload.extend_from_slice(&0u16.to_le_bytes()); // repeat
        payload.extend_from_slice(&[0u8; 6]); // reserved
        payload.extend_from_slice(&0u32.to_le_bytes()); // color
        push_string(&mut payload, tag.name);
    }
    push_chunk_header(out, 0x2018, payload.len());
    out.extend_from_slice(&payload);
}

fn push_string(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    out.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(bytes);
}

// --- helpers ----------------------------------------------------------------

fn temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let path = std::env::temp_dir().join(format!("acacia-aseprite-int-{label}-{id}"));
    fs::create_dir_all(&path).expect("create temp dir");
    path
}

fn solid_rgba(w: u16, h: u16, color: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(w as usize * h as usize * 4);
    for _ in 0..(w as usize * h as usize) {
        bytes.extend_from_slice(&color);
    }
    bytes
}

fn run_importer(label: &str, bytes: &[u8]) -> acacia_asset::ImportResult {
    let asset_dir = temp_dir(label);
    let cache_dir = temp_dir(&format!("{label}-cache"));
    let source = asset_dir.join("sample.aseprite");
    fs::write(&source, bytes).expect("write fixture");

    let mut ctx = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
    );
    ctx.asset_dir = Some(asset_dir.to_string_lossy().to_string());
    ctx.active_profile = PlatformProfile::default();

    let result = AsepriteImporter
        .import(&mut ctx)
        .expect("aseprite import should succeed");

    // Hold the dirs around the result so the cached output files outlive the
    // assertions. The caller drops them implicitly when the test ends.
    let _ = (asset_dir, cache_dir);
    result
}

fn read_animation(path: &str) -> StoredAnimationClip2D {
    let text = fs::read_to_string(path).expect("read animation toml");
    toml::from_str(&text).expect("parse animation toml")
}

// --- tests ------------------------------------------------------------------

#[test]
fn imports_three_frames_with_single_tag() {
    let red = solid_rgba(4, 4, [255, 0, 0, 255]);
    let green = solid_rgba(4, 4, [0, 255, 0, 255]);
    let blue = solid_rgba(4, 4, [0, 0, 255, 255]);
    let fixture = Fixture {
        width: 4,
        height: 4,
        frames: &[
            FrameSpec {
                duration_ms: 100,
                rgba: &red,
            },
            FrameSpec {
                duration_ms: 100,
                rgba: &green,
            },
            FrameSpec {
                duration_ms: 100,
                rgba: &blue,
            },
        ],
        tags: &[Tag {
            name: "walk",
            from: 0,
            to: 2,
            direction: AnimDir::Forward,
        }],
    };
    let bytes = build_aseprite(&fixture);
    let result = run_importer("tagged-uniform", &bytes);

    // 1 texture + 3 sprites + 1 atlas + 1 animation = 6 outputs.
    assert_eq!(result.outputs.len(), 6, "{:#?}", result.outputs);
    let counts = type_counts(&result);
    assert_eq!(counts.texture, 1);
    assert_eq!(counts.sprite, 3);
    assert_eq!(counts.atlas, 1);
    assert_eq!(counts.animation, 1);

    let anim_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "AnimationClip2D")
        .expect("animation output");
    let anim = read_animation(&anim_output.output_path);
    assert_eq!(anim.frames.len(), 3);
    assert!(
        (anim.frame_duration - 0.1).abs() < 1e-6,
        "expected uniform 0.1s, got {}",
        anim.frame_duration
    );
    assert!(
        anim.frame_durations.is_none(),
        "uniform-duration tag must elide frame_durations",
    );
    assert_eq!(anim.direction, PlaybackDirection::Forward);
}

#[test]
fn imports_variable_durations_into_frame_durations_vec() {
    let pixel = solid_rgba(2, 2, [255, 255, 255, 255]);
    let fixture = Fixture {
        width: 2,
        height: 2,
        frames: &[
            FrameSpec {
                duration_ms: 100,
                rgba: &pixel,
            },
            FrameSpec {
                duration_ms: 200,
                rgba: &pixel,
            },
            FrameSpec {
                duration_ms: 50,
                rgba: &pixel,
            },
        ],
        tags: &[Tag {
            name: "varied",
            from: 0,
            to: 2,
            direction: AnimDir::Forward,
        }],
    };
    let bytes = build_aseprite(&fixture);
    let result = run_importer("tagged-varied", &bytes);
    let anim_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "AnimationClip2D")
        .expect("animation output");
    let anim = read_animation(&anim_output.output_path);
    let durations = anim
        .frame_durations
        .as_ref()
        .expect("non-uniform tag must set frame_durations");
    assert_eq!(durations.len(), 3);
    assert!((durations[0] - 0.10).abs() < 1e-6);
    assert!((durations[1] - 0.20).abs() < 1e-6);
    assert!((durations[2] - 0.05).abs() < 1e-6);
    assert!((anim.frame_duration - 0.10).abs() < 1e-6);
}

#[test]
fn maps_tag_direction_through_to_playback_direction() {
    let pixel = solid_rgba(1, 1, [255, 255, 255, 255]);
    let fixture = Fixture {
        width: 1,
        height: 1,
        frames: &[
            FrameSpec {
                duration_ms: 100,
                rgba: &pixel,
            },
            FrameSpec {
                duration_ms: 100,
                rgba: &pixel,
            },
        ],
        tags: &[
            Tag {
                name: "rev",
                from: 0,
                to: 1,
                direction: AnimDir::Reverse,
            },
            Tag {
                name: "pp",
                from: 0,
                to: 1,
                direction: AnimDir::PingPong,
            },
        ],
    };
    let bytes = build_aseprite(&fixture);
    let result = run_importer("two-tags", &bytes);

    // 1 texture + 2 sprites + 1 atlas + 2 animations = 6.
    assert_eq!(result.outputs.len(), 6);

    let mut directions: Vec<PlaybackDirection> = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "AnimationClip2D")
        .map(|o| read_animation(&o.output_path).direction)
        .collect();
    directions.sort_by_key(|d| match d {
        PlaybackDirection::Forward => 0,
        PlaybackDirection::Reverse => 1,
        PlaybackDirection::PingPong => 2,
    });
    assert_eq!(
        directions,
        vec![PlaybackDirection::Reverse, PlaybackDirection::PingPong]
    );
}

#[test]
fn emits_one_default_animation_when_no_tags() {
    let pixel = solid_rgba(2, 2, [10, 20, 30, 255]);
    let fixture = Fixture {
        width: 2,
        height: 2,
        frames: &[
            FrameSpec {
                duration_ms: 100,
                rgba: &pixel,
            },
            FrameSpec {
                duration_ms: 100,
                rgba: &pixel,
            },
        ],
        tags: &[],
    };
    let bytes = build_aseprite(&fixture);
    let result = run_importer("untagged", &bytes);
    let counts = type_counts(&result);
    assert_eq!(counts.animation, 1);
    let anim_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "AnimationClip2D")
        .expect("animation output");
    let anim = read_animation(&anim_output.output_path);
    assert_eq!(anim.frames.len(), 2);
}

#[derive(Default, Debug)]
struct TypeCounts {
    texture: usize,
    sprite: usize,
    atlas: usize,
    animation: usize,
}

fn type_counts(result: &acacia_asset::ImportResult) -> TypeCounts {
    let mut c = TypeCounts::default();
    for o in &result.outputs {
        match o.type_name.as_str() {
            "Texture" => c.texture += 1,
            "Sprite" => c.sprite += 1,
            "TextureAtlas" => c.atlas += 1,
            "AnimationClip2D" => c.animation += 1,
            _ => {}
        }
    }
    c
}
