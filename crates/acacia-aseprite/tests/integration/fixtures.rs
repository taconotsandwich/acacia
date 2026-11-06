use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

pub(super) fn two_frame_fixture() -> Vec<u8> {
    let mut bytes = header(2, 2, 2);
    let frame0 = vec![
        chunk(0x2004, layer_payload()),
        chunk(0x2005, cel_payload([255, 0, 0, 255], 2, 2)),
        chunk(0x2018, tags_payload()),
        chunk(0x2022, slice_payload()),
    ];
    push_frame(&mut bytes, 80, &frame0);
    let frame1 = vec![chunk(0x2005, cel_payload([0, 255, 0, 255], 2, 2))];
    push_frame(&mut bytes, 120, &frame1);
    let size = bytes.len() as u32;
    bytes[0..4].copy_from_slice(&size.to_le_bytes());
    bytes
}

pub(super) fn tilemap_fixture() -> Vec<u8> {
    let mut bytes = header_with_pixel_ratio(1, 8, 6, [2, 1]);
    let chunks = vec![
        chunk(0x2023, tileset_payload(3, "Unused", 10)),
        chunk(0x2023, tileset_payload(7, "Sparse", 20)),
        chunk(0x2004, image_layer_payload("Backdrop")),
        chunk(0x2004, tilemap_layer_payload()),
        chunk(0x2005, tilemap_cel_payload(1, 2, 3)),
    ];
    push_frame(&mut bytes, 100, &chunks);
    let size = bytes.len() as u32;
    bytes[0..4].copy_from_slice(&size.to_le_bytes());
    bytes
}

pub(super) fn sparse_tilemap_fixture() -> Vec<u8> {
    let mut bytes = header_with_pixel_ratio(2, 8, 6, [2, 1]);
    let frame_zero = vec![
        chunk(0x2023, tileset_payload(3, "Unused", 10)),
        chunk(0x2023, tileset_payload(7, "Sparse", 20)),
        chunk(0x2004, image_layer_payload("Backdrop")),
        chunk(0x2004, tilemap_layer_payload()),
    ];
    push_frame(&mut bytes, 100, &frame_zero);
    let frame_one = vec![chunk(0x2005, tilemap_cel_payload(1, 2, 3))];
    push_frame(&mut bytes, 120, &frame_one);
    let size = bytes.len() as u32;
    bytes[0..4].copy_from_slice(&size.to_le_bytes());
    bytes
}

fn header(frames: u16, width: u16, height: u16) -> Vec<u8> {
    header_with_pixel_ratio(frames, width, height, [1, 1])
}

fn header_with_pixel_ratio(frames: u16, width: u16, height: u16, pixel_ratio: [u8; 2]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0xa5e0u16.to_le_bytes());
    bytes.extend_from_slice(&frames.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&32u16.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&100u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 8]);
    bytes.push(0);
    bytes.extend_from_slice(&[0; 3]);
    bytes.extend_from_slice(&256u16.to_le_bytes());
    bytes.extend_from_slice(&pixel_ratio);
    bytes.extend_from_slice(&[0; 8]);
    bytes.extend_from_slice(&[0; 84]);
    assert_eq!(bytes.len(), 128);
    bytes
}

fn push_frame(bytes: &mut Vec<u8>, duration: u16, chunks: &[Vec<u8>]) {
    let start = bytes.len();
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0xf1fau16.to_le_bytes());
    bytes.extend_from_slice(&(chunks.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&duration.to_le_bytes());
    bytes.extend_from_slice(&[0; 2]);
    bytes.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    for chunk in chunks {
        bytes.extend_from_slice(chunk);
    }
    let size = (bytes.len() - start) as u32;
    bytes[start..start + 4].copy_from_slice(&size.to_le_bytes());
}

fn chunk(kind: u16, payload: Vec<u8>) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&((payload.len() + 6) as u32).to_le_bytes());
    bytes.extend_from_slice(&kind.to_le_bytes());
    bytes.extend_from_slice(&payload);
    bytes
}

fn layer_payload() -> Vec<u8> {
    image_layer_payload("Layer")
}

fn image_layer_payload(name: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 8]);
    bytes.push(255);
    bytes.extend_from_slice(&[0; 3]);
    push_string(&mut bytes, name);
    bytes
}

fn cel_payload(color: [u8; 4], width: u16, height: u16) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&0i16.to_le_bytes());
    bytes.extend_from_slice(&0i16.to_le_bytes());
    bytes.push(255);
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&0i16.to_le_bytes());
    bytes.extend_from_slice(&[0; 5]);
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    let mut pixels = Vec::new();
    for _ in 0..u32::from(width) * u32::from(height) {
        pixels.extend_from_slice(&color);
    }
    bytes.extend_from_slice(&zlib(&pixels));
    bytes
}

fn tileset_payload(id: u32, name: &str, base: u8) -> Vec<u8> {
    let pixels = [
        0,
        0,
        0,
        0,
        base,
        base.saturating_add(20),
        base.saturating_add(40),
        255,
        base.saturating_add(60),
        base.saturating_add(80),
        base.saturating_add(100),
        255,
    ];
    let compressed = zlib(&pixels);
    let mut payload = Vec::new();
    payload.extend_from_slice(&id.to_le_bytes());
    payload.extend_from_slice(&6u32.to_le_bytes());
    payload.extend_from_slice(&3u32.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1i16.to_le_bytes());
    payload.extend_from_slice(&[0; 14]);
    push_string(&mut payload, name);
    payload.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    payload.extend_from_slice(&compressed);
    payload
}

fn tilemap_layer_payload() -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&2u16.to_le_bytes());
    payload.extend_from_slice(&[0; 8]);
    payload.push(255);
    payload.extend_from_slice(&[0; 3]);
    push_string(&mut payload, "Tiles");
    payload.extend_from_slice(&7u32.to_le_bytes());
    payload
}

fn tilemap_cel_payload(layer: u16, x: i16, y: i16) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&layer.to_le_bytes());
    payload.extend_from_slice(&x.to_le_bytes());
    payload.extend_from_slice(&y.to_le_bytes());
    payload.push(255);
    payload.extend_from_slice(&3u16.to_le_bytes());
    payload.extend_from_slice(&0i16.to_le_bytes());
    payload.extend_from_slice(&[0; 5]);
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&32u16.to_le_bytes());
    payload.extend_from_slice(&0x0000_ff00u32.to_le_bytes());
    payload.extend_from_slice(&1u32.to_le_bytes());
    payload.extend_from_slice(&2u32.to_le_bytes());
    payload.extend_from_slice(&4u32.to_le_bytes());
    payload.extend_from_slice(&[0; 10]);
    let raw = (2u32 << 8) | 1 | 4;
    payload.extend_from_slice(&zlib(&raw.to_le_bytes()));
    payload
}

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn tags_payload() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 8]);
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.push(3);
    bytes.extend_from_slice(&3u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 6]);
    bytes.extend_from_slice(&[0; 4]);
    push_string(&mut bytes, "bounce");
    bytes
}

fn slice_payload() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&3u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    push_string(&mut bytes, "body");
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&1i32.to_le_bytes());
    bytes.extend_from_slice(&1i32.to_le_bytes());
    bytes
}

fn push_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(&(value.len() as u16).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
}
