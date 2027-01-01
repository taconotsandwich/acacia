use std::io::Write;
use std::path::PathBuf;

use super::*;
use acacia_asset::{ImportTarget, ImporterSettings};
use acacia_binary::Value;
use acacia_core::{AssetId, Rect, Vector2};
use flate2::Compression;
use flate2::write::ZlibEncoder;

fn make_temp_dir() -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-aseprite-test-{id}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn zlib_compress(raw: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(raw).expect("zlib write");
    encoder.finish().expect("zlib finish")
}

fn push_string(buf: &mut Vec<u8>, s: &str) {
    buf.extend_from_slice(&(s.len() as u16).to_le_bytes());
    buf.extend_from_slice(s.as_bytes());
}

fn build_chunk(chunk_type: u16, payload: &[u8]) -> Vec<u8> {
    let size = (6 + payload.len()) as u32;
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&chunk_type.to_le_bytes());
    out.extend_from_slice(payload);
    out
}

fn build_frame(duration_ms: u16, chunks: &[Vec<u8>]) -> Vec<u8> {
    let body_len: usize = chunks.iter().map(Vec::len).sum();
    let total = (16 + body_len) as u32;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&0xF1FAu16.to_le_bytes());
    out.extend_from_slice(&(chunks.len() as u16).to_le_bytes());
    out.extend_from_slice(&duration_ms.to_le_bytes());
    out.extend_from_slice(&[0u8; 2]);
    out.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    for chunk in chunks {
        out.extend_from_slice(chunk);
    }
    out
}

fn build_aseprite_file(
    width: u16,
    height: u16,
    color_depth: u16,
    transparent_index: u8,
    frames: &[Vec<u8>],
) -> Vec<u8> {
    let frames_len: usize = frames.iter().map(Vec::len).sum();
    let total = (128 + frames_len) as u32;
    let mut out = vec![0u8; 128];
    out[0..4].copy_from_slice(&total.to_le_bytes());
    out[4..6].copy_from_slice(&0xA5E0u16.to_le_bytes());
    out[6..8].copy_from_slice(&(frames.len() as u16).to_le_bytes());
    out[8..10].copy_from_slice(&width.to_le_bytes());
    out[10..12].copy_from_slice(&height.to_le_bytes());
    out[12..14].copy_from_slice(&color_depth.to_le_bytes());
    out[14..18].copy_from_slice(&1u32.to_le_bytes());
    out[18..20].copy_from_slice(&100u16.to_le_bytes());
    out[28] = transparent_index;
    for frame in frames {
        out.extend_from_slice(frame);
    }
    out
}

fn layer_chunk(
    flags: u16,
    layer_type: u16,
    child_level: u16,
    blend_mode: u16,
    opacity: u8,
    name: &str,
    tileset_idx: Option<u32>,
) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&flags.to_le_bytes());
    p.extend_from_slice(&layer_type.to_le_bytes());
    p.extend_from_slice(&child_level.to_le_bytes());
    p.extend_from_slice(&0u16.to_le_bytes());
    p.extend_from_slice(&0u16.to_le_bytes());
    p.extend_from_slice(&blend_mode.to_le_bytes());
    p.push(opacity);
    p.extend_from_slice(&[0u8; 3]);
    push_string(&mut p, name);
    if let Some(ts) = tileset_idx {
        p.extend_from_slice(&ts.to_le_bytes());
    }
    build_chunk(0x2004, &p)
}

fn compressed_cel_chunk(
    layer_index: u16,
    pos: [i16; 2],
    opacity: u8,
    z_index: i16,
    size: [u16; 2],
    pixels: &[u8],
) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&layer_index.to_le_bytes());
    p.extend_from_slice(&pos[0].to_le_bytes());
    p.extend_from_slice(&pos[1].to_le_bytes());
    p.push(opacity);
    p.extend_from_slice(&2u16.to_le_bytes());
    p.extend_from_slice(&z_index.to_le_bytes());
    p.extend_from_slice(&[0u8; 5]);
    p.extend_from_slice(&size[0].to_le_bytes());
    p.extend_from_slice(&size[1].to_le_bytes());
    p.extend_from_slice(&zlib_compress(pixels));
    build_chunk(0x2005, &p)
}

fn linked_cel_chunk(layer_index: u16, opacity: u8, z_index: i16, target_frame: u16) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&layer_index.to_le_bytes());
    p.extend_from_slice(&0i16.to_le_bytes());
    p.extend_from_slice(&0i16.to_le_bytes());
    p.push(opacity);
    p.extend_from_slice(&1u16.to_le_bytes());
    p.extend_from_slice(&z_index.to_le_bytes());
    p.extend_from_slice(&[0u8; 5]);
    p.extend_from_slice(&target_frame.to_le_bytes());
    build_chunk(0x2005, &p)
}

fn palette_chunk(entries: &[(u32, [u8; 4])]) -> Vec<u8> {
    let first = entries.iter().map(|(i, _)| *i).min().unwrap_or(0);
    let last = entries.iter().map(|(i, _)| *i).max().unwrap_or(0);
    let mut p = Vec::new();
    p.extend_from_slice(&(last + 1).to_le_bytes());
    p.extend_from_slice(&first.to_le_bytes());
    p.extend_from_slice(&last.to_le_bytes());
    p.extend_from_slice(&[0u8; 8]);
    for idx in first..=last {
        let color = entries
            .iter()
            .find(|(i, _)| *i == idx)
            .map_or([0, 0, 0, 255], |(_, c)| *c);
        p.extend_from_slice(&0u16.to_le_bytes());
        p.extend_from_slice(&color);
    }
    build_chunk(0x2019, &p)
}

fn slice_chunk_raw(
    name: &str,
    frame: u32,
    origin: [i32; 2],
    size: [u32; 2],
    nine_slice: Option<[i32; 4]>,
    pivot: Option<[i32; 2]>,
) -> Vec<u8> {
    let mut flags = 0u32;
    if nine_slice.is_some() {
        flags |= 1;
    }
    if pivot.is_some() {
        flags |= 2;
    }
    let mut p = Vec::new();
    p.extend_from_slice(&1u32.to_le_bytes());
    p.extend_from_slice(&flags.to_le_bytes());
    p.extend_from_slice(&0u32.to_le_bytes());
    push_string(&mut p, name);
    p.extend_from_slice(&frame.to_le_bytes());
    p.extend_from_slice(&origin[0].to_le_bytes());
    p.extend_from_slice(&origin[1].to_le_bytes());
    p.extend_from_slice(&size[0].to_le_bytes());
    p.extend_from_slice(&size[1].to_le_bytes());
    if let Some([cx, cy, cw, ch]) = nine_slice {
        p.extend_from_slice(&cx.to_le_bytes());
        p.extend_from_slice(&cy.to_le_bytes());
        p.extend_from_slice(&(cw as u32).to_le_bytes());
        p.extend_from_slice(&(ch as u32).to_le_bytes());
    }
    if let Some([px, py]) = pivot {
        p.extend_from_slice(&px.to_le_bytes());
        p.extend_from_slice(&py.to_le_bytes());
    }
    build_chunk(0x2022, &p)
}

fn slice_chunk(
    name: &str,
    frame: u32,
    rect: [i32; 4],
    nine_slice: Option<[i32; 4]>,
    pivot: Option<[i32; 2]>,
) -> Vec<u8> {
    slice_chunk_raw(
        name,
        frame,
        [rect[0], rect[1]],
        [rect[2] as u32, rect[3] as u32],
        nine_slice,
        pivot,
    )
}

fn read_stored_sprite(path: &str) -> acacia_render2d::sprite_asset::StoredSprite {
    let bytes = fs::read(path).expect("read sprite cache");
    acacia_binary::from_value(acacia_binary::binary_value::decode(&bytes).expect("decode sprite AVAL"))
        .expect("convert sprite value")
}

fn read_stored_atlas(path: &str) -> acacia_render2d::sprite_asset::StoredTextureAtlas {
    let bytes = fs::read(path).expect("read atlas cache");
    acacia_binary::from_value(acacia_binary::binary_value::decode(&bytes).expect("decode atlas AVAL"))
        .expect("convert atlas value")
}

#[test]
fn multi_frame_rgba_with_linked_cel_and_hidden_group_imports_sprites_and_atlas() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();
    let ase_path = dir.join("hero.aseprite");

    let red_2x2: Vec<u8> = [255, 0, 0, 255].repeat(4);
    let blue_2x2: Vec<u8> = [0, 0, 255, 255].repeat(4);
    let green_2x2: Vec<u8> = [0, 255, 0, 255].repeat(4);

    let f0 = build_frame(
        100,
        &[
            layer_chunk(1, 0, 0, 0, 255, "Base", None),
            layer_chunk(0, 1, 0, 0, 255, "HiddenGroup", None),
            layer_chunk(1, 0, 1, 0, 255, "ChildOfHidden", None),
            slice_chunk("bounds", 0, [0, 0, 4, 4], None, Some([2, 4])),
            compressed_cel_chunk(0, [1, 1], 255, 0, [2, 2], &red_2x2),
            compressed_cel_chunk(2, [0, 0], 255, 0, [2, 2], &green_2x2),
        ],
    );
    let f1 = build_frame(100, &[linked_cel_chunk(0, 255, 0, 0)]);
    let f2 = build_frame(100, &[compressed_cel_chunk(0, [0, 0], 255, 0, [2, 2], &blue_2x2)]);
    let bytes = build_aseprite_file(4, 4, 32, 0, &[f0, f1, f2]);
    fs::write(&ase_path, bytes).expect("write aseprite");

    let settings = ImporterSettings::new([
        ("pixels_per_unit", Value::Float(16.0)),
        ("compression", Value::String("none".to_string())),
    ])
    .unwrap();
    let ctx = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        ase_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        settings,
        ImportTarget::default(),
    );

    let result = AsepriteImporter.execute(&ctx, &mut ()).expect("import hero.aseprite");
    assert_eq!(result.outputs.len(), 5);

    let sprite0 = result
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/frame_0.acaciadata"))
        .expect("frame_0 output");
    let stored0 = read_stored_sprite(&sprite0.output_path);
    assert_eq!(stored0.pixels_per_unit, 16.0);
    assert_eq!(stored0.pivot, [0.5, 0.0]);
    assert_eq!(
        stored0.trim_rect,
        Some(Rect::from_min_max(Vector2::new(1.0, 1.0), Vector2::new(3.0, 3.0)))
    );

    let atlas_out = result
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("atlas.acaciadata"))
        .expect("atlas output");
    let atlas = read_stored_atlas(&atlas_out.output_path);
    assert_eq!(atlas.sprites.len(), 3);

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn single_frame_slices_auto_emit_named_nine_slice_sprites() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();
    let ase_path = dir.join("ui.ase");

    let solid_8x8: Vec<u8> = [200, 180, 120, 255].repeat(64);
    let f0 = build_frame(
        100,
        &[
            layer_chunk(1, 0, 0, 0, 255, "UI", None),
            compressed_cel_chunk(0, [0, 0], 255, 0, [8, 8], &solid_8x8),
            slice_chunk("dialog_box", 0, [0, 0, 8, 8], Some([2, 1, 4, 5]), Some([4, 4])),
            slice_chunk("icon.ok", 0, [2, 2, 4, 4], None, None),
        ],
    );
    fs::write(&ase_path, build_aseprite_file(8, 8, 32, 0, &[f0])).expect("write ui.ase");

    let ctx = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        ase_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );

    let result = AsepriteImporter.execute(&ctx, &mut ()).expect("import ui.ase");
    assert_eq!(result.outputs.len(), 4);

    let dialog = result
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/dialog_box.acaciadata"))
        .expect("dialog_box sprite");
    let stored = read_stored_sprite(&dialog.output_path);
    assert_eq!(stored.border, Some([2.0, 2.0, 2.0, 1.0]));
    assert_eq!(stored.pivot, [0.5, 0.5]);

    assert!(
        result
            .outputs
            .iter()
            .any(|o| o.subasset.as_deref() == Some("sprite/icon.ok.acaciadata")),
        "slice dot names must not have extension stripped"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn indexed_palette_respects_transparent_index_on_normal_vs_background_layers() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();
    let ase_path = dir.join("indexed.aseprite");

    let f_normal = build_frame(
        100,
        &[
            palette_chunk(&[(0, [255, 0, 255, 255]), (1, [255, 255, 255, 255])]),
            layer_chunk(1, 0, 0, 0, 255, "Fg", None),
            compressed_cel_chunk(0, [0, 0], 255, 0, [2, 1], &[0, 1]),
        ],
    );
    fs::write(&ase_path, build_aseprite_file(2, 1, 8, 0, &[f_normal])).expect("write indexed");

    let settings = ImporterSettings::new([
        ("trim", Value::Boolean(true)),
        ("compression", Value::String("none".to_string())),
    ])
    .unwrap();
    let ctx = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        ase_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        settings.clone(),
        ImportTarget::default(),
    );
    let result = AsepriteImporter.execute(&ctx, &mut ()).expect("import normal indexed");
    let sprite = read_stored_sprite(&result.outputs[1].output_path);
    assert_eq!(
        sprite.trim_rect,
        Some(Rect::from_min_max(Vector2::new(1.0, 0.0), Vector2::new(2.0, 1.0)))
    );

    let bg_path = dir.join("bg.aseprite");
    let f_bg = build_frame(
        100,
        &[
            palette_chunk(&[(0, [255, 0, 255, 255]), (1, [255, 255, 255, 255])]),
            layer_chunk(3, 0, 0, 0, 255, "Bg", None),
            compressed_cel_chunk(0, [0, 0], 255, 0, [2, 1], &[0, 1]),
        ],
    );
    fs::write(&bg_path, build_aseprite_file(2, 1, 8, 0, &[f_bg])).expect("write bg");
    let ctx_bg = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        bg_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        settings,
        ImportTarget::default(),
    );
    let res_bg = AsepriteImporter.execute(&ctx_bg, &mut ()).expect("import bg indexed");
    let sprite_bg = read_stored_sprite(&res_bg.outputs[1].output_path);
    assert_eq!(sprite_bg.trim_rect, None);

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn embedded_tileset_and_tilemap_cel_composite_with_flips() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();
    let ase_path = dir.join("map.aseprite");

    let mut tile_pixels = vec![0u8; 2 * 2 * 4];
    tile_pixels.extend_from_slice(&[255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let comp_tiles = zlib_compress(&tile_pixels);

    let mut ts_payload = Vec::new();
    ts_payload.extend_from_slice(&7u32.to_le_bytes());
    ts_payload.extend_from_slice(&2u32.to_le_bytes());
    ts_payload.extend_from_slice(&2u32.to_le_bytes());
    ts_payload.extend_from_slice(&2u16.to_le_bytes());
    ts_payload.extend_from_slice(&2u16.to_le_bytes());
    ts_payload.extend_from_slice(&1i16.to_le_bytes());
    ts_payload.extend_from_slice(&[0u8; 14]);
    push_string(&mut ts_payload, "Ground");
    ts_payload.extend_from_slice(&(comp_tiles.len() as u32).to_le_bytes());
    ts_payload.extend_from_slice(&comp_tiles);
    let ts_chunk = build_chunk(0x2023, &ts_payload);

    let x_flip = 0x8000_0000u32;
    let mut raw_cells = Vec::new();
    raw_cells.extend_from_slice(&1u32.to_le_bytes());
    raw_cells.extend_from_slice(&(1u32 | x_flip).to_le_bytes());
    let comp_cells = zlib_compress(&raw_cells);

    let mut cel_p = Vec::new();
    cel_p.extend_from_slice(&0u16.to_le_bytes());
    cel_p.extend_from_slice(&0i16.to_le_bytes());
    cel_p.extend_from_slice(&0i16.to_le_bytes());
    cel_p.push(255);
    cel_p.extend_from_slice(&3u16.to_le_bytes());
    cel_p.extend_from_slice(&0i16.to_le_bytes());
    cel_p.extend_from_slice(&[0u8; 5]);
    cel_p.extend_from_slice(&2u16.to_le_bytes());
    cel_p.extend_from_slice(&1u16.to_le_bytes());
    cel_p.extend_from_slice(&32u16.to_le_bytes());
    cel_p.extend_from_slice(&0x1FFF_FFFFu32.to_le_bytes());
    cel_p.extend_from_slice(&x_flip.to_le_bytes());
    cel_p.extend_from_slice(&0x4000_0000u32.to_le_bytes());
    cel_p.extend_from_slice(&0x2000_0000u32.to_le_bytes());
    cel_p.extend_from_slice(&[0u8; 10]);
    cel_p.extend_from_slice(&comp_cells);
    let tm_cel = build_chunk(0x2005, &cel_p);

    let frame = build_frame(100, &[ts_chunk, layer_chunk(1, 2, 0, 0, 255, "Tiles", Some(7)), tm_cel]);
    fs::write(&ase_path, build_aseprite_file(4, 2, 32, 0, &[frame])).expect("write tilemap ase");

    let ctx = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        ase_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        ImporterSettings::empty(),
        ImportTarget::default(),
    );
    let result = AsepriteImporter.execute(&ctx, &mut ()).expect("import tilemap ase");
    let sprite = read_stored_sprite(&result.outputs[1].output_path);
    assert_eq!(
        sprite.trim_rect,
        Some(Rect::from_min_max(Vector2::new(0.0, 0.0), Vector2::new(4.0, 1.0)))
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn rejects_unknown_settings_bad_magic_and_corrupt_zlib_lengths() {
    let bad_settings = ImporterSettings::new([("unknown_option", Value::Boolean(true))]).unwrap();
    assert!(decode_aseprite_settings(&bad_settings).is_err());

    let mut bad_magic = vec![0u8; 128];
    bad_magic[4..6].copy_from_slice(&0x1234u16.to_le_bytes());
    assert!(parse_aseprite(&bad_magic).unwrap_err().contains("magic"));

    let mut bad_cel = Vec::new();
    bad_cel.extend_from_slice(&0u16.to_le_bytes());
    bad_cel.extend_from_slice(&0i16.to_le_bytes());
    bad_cel.extend_from_slice(&0i16.to_le_bytes());
    bad_cel.push(255);
    bad_cel.extend_from_slice(&2u16.to_le_bytes());
    bad_cel.extend_from_slice(&0i16.to_le_bytes());
    bad_cel.extend_from_slice(&[0u8; 5]);
    bad_cel.extend_from_slice(&2u16.to_le_bytes());
    bad_cel.extend_from_slice(&2u16.to_le_bytes());
    bad_cel.extend_from_slice(&zlib_compress(&[0u8; 8]));
    let frame = build_frame(
        100,
        &[layer_chunk(1, 0, 0, 0, 255, "L", None), build_chunk(0x2005, &bad_cel)],
    );
    let err = parse_aseprite(&build_aseprite_file(2, 2, 32, 0, &[frame])).unwrap_err();
    assert!(err.contains("byte length mismatch"), "unexpected error: {err}");
}

#[test]
fn rejects_slice_key_larger_than_canvas_or_outside_canvas() {
    let solid_4x4 = [255u8; 4 * 4 * 4];
    for (origin, size) in [
        ([0, 0], [65_536, 65_536]),
        ([0, 0], [u32::MAX, u32::MAX]),
        ([-1, 0], [4, 4]),
        ([1, 1], [4, 4]),
    ] {
        let frame = build_frame(
            100,
            &[
                layer_chunk(1, 0, 0, 0, 255, "L", None),
                compressed_cel_chunk(0, [0, 0], 255, 0, [4, 4], &solid_4x4),
                slice_chunk_raw("bad_slice", 0, origin, size, None, None),
            ],
        );
        let bytes = build_aseprite_file(4, 4, 32, 0, &[frame]);
        let err = parse_aseprite(&bytes).expect_err("out-of-canvas slice key must be rejected");
        assert!(
            err.contains("lie outside canvas"),
            "expected out-of-canvas error for origin={origin:?} size={size:?}, got: {err}"
        );
    }
}

#[test]
fn rejects_multiple_compressed_cels_exceeding_whole_file_decode_budget() {
    // Five 2048x2048 RGBA cels are 16 MiB each (below 64 MiB individually)
    // and total 80 MiB (above the 64 MiB whole-file decode budget).
    let zero_16mib = vec![0u8; 2048 * 2048 * 4];
    let comp_cel = compressed_cel_chunk(0, [0, 0], 255, 0, [2048, 2048], &zero_16mib);
    let f0 = build_frame(100, &[layer_chunk(1, 0, 0, 0, 255, "L", None), comp_cel.clone()]);
    let other_frame = build_frame(100, std::slice::from_ref(&comp_cel));
    let bytes = build_aseprite_file(
        2048,
        2048,
        32,
        0,
        &[
            f0,
            other_frame.clone(),
            other_frame.clone(),
            other_frame.clone(),
            other_frame,
        ],
    );
    let err = parse_aseprite(&bytes).expect_err("80 MiB across 5 cels must exceed 64 MiB file budget");
    assert!(
        err.contains("exceeds remaining file decode budget"),
        "unexpected error: {err}"
    );
}

#[test]
fn streams_max_canvas_empty_frames_without_allocating_per_frame_canvases() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();
    let ase_path = dir.join("sparse_max.aseprite");

    let mut frames = Vec::with_capacity(512);
    frames.push(build_frame(100, &[layer_chunk(1, 0, 0, 0, 255, "Base", None)]));
    let empty_frame = build_frame(100, &[]);
    for _ in 1..512 {
        frames.push(empty_frame.clone());
    }
    // 512 frames at 16384x16384 would take 512 GiB if full canvases were kept.
    fs::write(&ase_path, build_aseprite_file(16_384, 16_384, 32, 0, &frames)).expect("write sparse_max");

    let settings = ImporterSettings::new([("compression", Value::String("none".to_string()))]).unwrap();
    let ctx = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        ase_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        settings,
        ImportTarget::default(),
    );
    let result = AsepriteImporter.execute(&ctx, &mut ()).expect("import sparse_max");
    // 1 texture + 512 1x1 placeholder sprites + 1 atlas = 514 outputs.
    assert_eq!(result.outputs.len(), 514);

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn large_off_canvas_tilemap_cel_clips_to_canvas_in_bounded_work() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();
    let ase_path = dir.join("clipped_tilemap.aseprite");

    // 2 tiles of 256x256 indexed pixels: tile 0 empty, tile 1 filled with palette index 1.
    let mut tile_pixels = vec![0u8; 256 * 256];
    tile_pixels.extend(std::iter::repeat_n(1u8, 256 * 256));
    let comp_tiles = zlib_compress(&tile_pixels);

    let mut ts_payload = Vec::new();
    ts_payload.extend_from_slice(&3u32.to_le_bytes());
    ts_payload.extend_from_slice(&2u32.to_le_bytes());
    ts_payload.extend_from_slice(&2u32.to_le_bytes());
    ts_payload.extend_from_slice(&256u16.to_le_bytes());
    ts_payload.extend_from_slice(&256u16.to_le_bytes());
    ts_payload.extend_from_slice(&1i16.to_le_bytes());
    ts_payload.extend_from_slice(&[0u8; 14]);
    push_string(&mut ts_payload, "HugeTiles");
    ts_payload.extend_from_slice(&(comp_tiles.len() as u32).to_le_bytes());
    ts_payload.extend_from_slice(&comp_tiles);
    let ts_chunk = build_chunk(0x2023, &ts_payload);

    // 1024 x 1024 tilemap cel of 256x256 tiles (68.7 billion total tile pixels if unclipped),
    // placed at (-255, -255) on a 2x2 canvas so only tile (0,0)'s bottom-right pixel lands at (0,0).
    let mut raw_cells = vec![0u8; 1024 * 1024 * 4];
    raw_cells[0..4].copy_from_slice(&1u32.to_le_bytes());
    let comp_cells = zlib_compress(&raw_cells);

    let mut cel_p = Vec::new();
    cel_p.extend_from_slice(&0u16.to_le_bytes());
    cel_p.extend_from_slice(&(-255i16).to_le_bytes());
    cel_p.extend_from_slice(&(-255i16).to_le_bytes());
    cel_p.push(255);
    cel_p.extend_from_slice(&3u16.to_le_bytes());
    cel_p.extend_from_slice(&0i16.to_le_bytes());
    cel_p.extend_from_slice(&[0u8; 5]);
    cel_p.extend_from_slice(&1024u16.to_le_bytes());
    cel_p.extend_from_slice(&1024u16.to_le_bytes());
    cel_p.extend_from_slice(&32u16.to_le_bytes());
    cel_p.extend_from_slice(&0x1FFF_FFFFu32.to_le_bytes());
    cel_p.extend_from_slice(&0x8000_0000u32.to_le_bytes());
    cel_p.extend_from_slice(&0x4000_0000u32.to_le_bytes());
    cel_p.extend_from_slice(&0x2000_0000u32.to_le_bytes());
    cel_p.extend_from_slice(&[0u8; 10]);
    cel_p.extend_from_slice(&comp_cells);
    let tm_cel = build_chunk(0x2005, &cel_p);

    let frame = build_frame(
        100,
        &[
            palette_chunk(&[(0, [0, 0, 0, 0]), (1, [20, 220, 100, 255])]),
            ts_chunk,
            layer_chunk(1, 2, 0, 0, 255, "Tiles", Some(3)),
            tm_cel,
        ],
    );
    fs::write(&ase_path, build_aseprite_file(2, 2, 8, 0, &[frame])).expect("write clipped_tilemap");

    let settings = ImporterSettings::new([("compression", Value::String("none".to_string()))]).unwrap();
    let ctx = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        ase_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        settings,
        ImportTarget::default(),
    );
    let result = AsepriteImporter.execute(&ctx, &mut ()).expect("import clipped_tilemap");
    let sprite = read_stored_sprite(&result.outputs[1].output_path);
    assert_eq!(
        sprite.trim_rect,
        Some(Rect::from_min_max(Vector2::new(0.0, 0.0), Vector2::new(1.0, 1.0)))
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn rejects_slices_mode_when_slices_times_frames_exceeds_emitted_sprite_cap() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();

    let settings = ImporterSettings::new([
        ("import_mode", Value::String("slices".to_string())),
        ("compression", Value::String("none".to_string())),
    ])
    .unwrap();

    for (slice_count, frame_count, expected_emitted) in [(2_049usize, 2usize, 4_098usize), (4_096, 4_096, 16_777_216)] {
        let ase_path = dir.join(format!("many_{slice_count}x{frame_count}.aseprite"));
        let mut first_chunks = Vec::with_capacity(1 + slice_count);
        first_chunks.push(layer_chunk(1, 0, 0, 0, 255, "Base", None));
        for idx in 0..slice_count {
            first_chunks.push(slice_chunk(&format!("s{idx}"), 0, [0, 0, 1, 1], None, None));
        }
        let mut frames = Vec::with_capacity(frame_count);
        frames.push(build_frame(100, &first_chunks));
        let empty_frame = build_frame(100, &[]);
        for _ in 1..frame_count {
            frames.push(empty_frame.clone());
        }
        fs::write(&ase_path, build_aseprite_file(1, 1, 32, 0, &frames)).expect("write many slices aseprite");

        let ctx = acacia_import_test_support::requests::execute_request_for(
            AssetId::new(),
            ase_path.to_string_lossy().to_string(),
            cache.to_string_lossy().to_string(),
            dir.to_string_lossy().to_string(),
            settings.clone(),
            ImportTarget::default(),
        );
        let err = AsepriteImporter
            .execute(&ctx, &mut ())
            .expect_err("slices x frames above emitted sprite cap must fail");
        let msg = err.to_string();
        assert!(
            msg.contains(&format!("emits {expected_emitted} slice sprites, exceeding limit 4096")),
            "unexpected error for {slice_count}x{frame_count}: {msg}"
        );
    }

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}

#[test]
fn rejects_zero_and_over_cap_frame_counts_with_parser_message_and_writes_nothing() {
    let dir = make_temp_dir();
    let cache = make_temp_dir();
    let settings = ImporterSettings::new([("compression", Value::String("none".to_string()))]).unwrap();
    let empty_frame = build_frame(100, &[]);

    for frame_count in [0usize, 4_097usize] {
        let ase_path = dir.join(format!("frames_{frame_count}.aseprite"));
        let frames = vec![empty_frame.clone(); frame_count];
        fs::write(&ase_path, build_aseprite_file(2, 2, 32, 0, &frames)).expect("write frame-cap test file");

        let ctx = acacia_import_test_support::requests::execute_request_for(
            AssetId::new(),
            ase_path.to_string_lossy().to_string(),
            cache.to_string_lossy().to_string(),
            dir.to_string_lossy().to_string(),
            settings.clone(),
            ImportTarget::default(),
        );
        let err = AsepriteImporter
            .execute(&ctx, &mut ())
            .expect_err("out-of-range frame count must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains(&format!("frame count {frame_count} must be in 1..=4096")),
            "unexpected error for {frame_count} frames: {msg}"
        );
        assert!(
            fs::read_dir(&cache).expect("read cache dir").next().is_none(),
            "refused import for {frame_count} frames must write nothing to cache"
        );
    }

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}
