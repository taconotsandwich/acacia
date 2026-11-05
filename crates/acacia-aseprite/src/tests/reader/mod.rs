use super::*;
use crate::{CelContent, ColorProfile, LayerKind, TagDirection};
use flate2::Compression;
use flate2::write::ZlibEncoder;
use std::io::Write;

#[test]
fn decodes_current_rgba_document() {
    let bytes = fixture(&[0x2004, 0x2005], |chunk_type| match chunk_type {
        0x2004 => layer_payload("Layer"),
        0x2005 => cel_payload([12, 34, 56, 255]),
        _ => unreachable!(),
    });
    let document = decode_document(&bytes).unwrap();
    assert_eq!(document.header.width, 1);
    assert_eq!(document.header.height, 1);
    assert_eq!(document.layers.len(), 1);
    assert_eq!(document.frames.len(), 1);
    assert_eq!(document.frames[0].duration_ms, 100);
    let CelContent::Image(image) = &document.frames[0].cels[0].content else {
        panic!("expected image cel");
    };
    assert_eq!(image.pixels, [12, 34, 56, 255]);
}

#[test]
fn decodes_all_current_tag_directions_and_repeat_count() {
    let bytes = fixture(&[0x2004, 0x2005, 0x2018], |chunk_type| match chunk_type {
        0x2004 => layer_payload("Layer"),
        0x2005 => cel_payload([0, 0, 0, 0]),
        0x2018 => tags_payload(),
        _ => unreachable!(),
    });
    let document = decode_document(&bytes).unwrap();
    assert_eq!(document.tags.len(), 4);
    assert_eq!(document.tags[0].direction, TagDirection::Forward);
    assert_eq!(document.tags[1].direction, TagDirection::Reverse);
    assert_eq!(document.tags[2].direction, TagDirection::PingPong);
    assert_eq!(document.tags[3].direction, TagDirection::PingPongReverse);
    assert_eq!(document.tags[3].repeat_count, 4);
}

#[test]
fn decodes_current_raw_cel_written_by_the_editor_option() {
    let bytes = fixture(&[0x2004, 0x2005], |chunk_type| match chunk_type {
        0x2004 => layer_payload("Layer"),
        0x2005 => raw_cel_payload([91, 72, 53, 255]),
        _ => unreachable!(),
    });
    let document = decode_document(&bytes).unwrap();
    let CelContent::Image(image) = &document.frames[0].cels[0].content else {
        panic!("expected image cel");
    };
    assert_eq!(image.pixels, [91, 72, 53, 255]);
}

#[test]
fn decodes_current_reference_cel_with_precise_bounds() {
    let bytes = fixture(&[0x2004, 0x2005, 0x2006], |chunk_type| match chunk_type {
        0x2004 => reference_layer_payload("Reference"),
        0x2005 => cel_payload([91, 72, 53, 255]),
        0x2006 => cel_extra_payload(),
        _ => unreachable!(),
    });
    let document = decode_document(&bytes).unwrap();
    let bounds = document.frames[0].cels[0].precise_bounds.unwrap();
    assert_eq!(
        [bounds.x, bounds.y, bounds.width, bounds.height],
        [0.0, 0.0, 1.0, 1.0]
    );
}

#[test]
fn reference_cel_requires_current_precise_bounds_chunk() {
    let bytes = fixture(&[0x2004, 0x2005], |chunk_type| match chunk_type {
        0x2004 => reference_layer_payload("Reference"),
        0x2005 => cel_payload([0, 0, 0, 0]),
        _ => unreachable!(),
    });
    let error = decode_document(&bytes).unwrap_err();
    assert!(matches!(error, AsepriteError::Invalid { .. }));
    assert!(error.to_string().contains("has no precise bounds"));
}

#[test]
fn cel_extra_rejects_non_reference_layer() {
    let bytes = fixture(&[0x2004, 0x2005, 0x2006], |chunk_type| match chunk_type {
        0x2004 => layer_payload("Layer"),
        0x2005 => cel_payload([0, 0, 0, 0]),
        0x2006 => cel_extra_payload(),
        _ => unreachable!(),
    });
    let error = decode_document(&bytes).unwrap_err();
    assert!(matches!(error, AsepriteError::Invalid { .. }));
    assert!(error.to_string().contains("non-reference layer"));
}

#[test]
fn accepts_standard_srgb_profile_with_unused_zero_gamma() {
    let bytes = fixture(&[0x2007, 0x2004], |chunk_type| match chunk_type {
        0x2007 => color_profile_payload(1, 0, 0),
        0x2004 => layer_payload("Layer"),
        _ => unreachable!(),
    });
    let document = decode_document(&bytes).unwrap();
    assert_eq!(
        document.header.color_profile,
        ColorProfile::Srgb { fixed_gamma: None }
    );
}

#[test]
fn fixed_gamma_without_profile_is_a_gamma_encoded_srgb_space() {
    let bytes = fixture(&[0x2007, 0x2004], |chunk_type| match chunk_type {
        0x2007 => color_profile_payload(0, 1, 65_536),
        0x2004 => layer_payload("Layer"),
        _ => unreachable!(),
    });
    let document = decode_document(&bytes).unwrap();
    assert_eq!(
        document.header.color_profile,
        ColorProfile::Srgb {
            fixed_gamma: Some(1.0)
        }
    );
}

#[test]
fn accepts_current_empty_frame_without_using_the_ignored_word_count() {
    let mut bytes = fixture(&[0x2004], |_| layer_payload("Layer"));
    bytes[6..8].copy_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&FRAME_MAGIC.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&100u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 2]);
    bytes.extend_from_slice(&0u32.to_le_bytes());
    let file_size = bytes.len() as u32;
    bytes[0..4].copy_from_slice(&file_size.to_le_bytes());

    let document = decode_document(&bytes).unwrap();
    assert_eq!(document.frames.len(), 2);
    assert!(document.frames[1].cels.is_empty());
}

#[test]
fn indexed_document_requires_an_embedded_palette_chunk() {
    let mut bytes = fixture(&[0x2004], |_| layer_payload("Layer"));
    bytes[12..14].copy_from_slice(&8u16.to_le_bytes());
    let error = decode_document(&bytes).unwrap_err();
    assert!(matches!(error, AsepriteError::Invalid { .. }));
    assert!(error.to_string().contains("no palette chunk"));
}

#[test]
fn sprite_user_data_attaches_after_the_authoritative_palette() {
    let bytes = fixture(&[0x2019, 0x2020, 0x2004], |chunk_type| match chunk_type {
        0x2019 => palette_payload([4, 5, 6, 255]),
        0x2020 => user_text_payload("sprite-data"),
        0x2004 => layer_payload("Layer"),
        _ => unreachable!(),
    });
    let document = decode_document(&bytes).unwrap();
    assert_eq!(document.user_data.text.as_deref(), Some("sprite-data"));
}

#[test]
fn decodes_current_compact_palette_chunk() {
    let mut bytes = fixture(&[0x0004, 0x2004], |chunk_type| match chunk_type {
        0x0004 => compact_palette_payload([9, 8, 7]),
        0x2004 => layer_payload("Layer"),
        _ => unreachable!(),
    });
    bytes[12..14].copy_from_slice(&8u16.to_le_bytes());
    let document = decode_document(&bytes).unwrap();
    assert_eq!(document.frames[0].palette[0].rgba, [9, 8, 7, 255]);
}

#[test]
fn decodes_sparse_tileset_id_tile_id_shift_and_transform_flags() {
    let bytes = tilemap_fixture(2);
    let document = decode_document(&bytes).unwrap();
    assert!(matches!(
        document.layers[0].kind,
        LayerKind::Tilemap { tileset_id: 7 }
    ));
    assert_eq!(document.tilesets[0].id, 7);
    let CelContent::Tilemap(tilemap) = &document.frames[0].cels[0].content else {
        panic!("expected tilemap cel");
    };
    assert_eq!(tilemap.cells[0].tile_id, 2);
    assert!(tilemap.cells[0].flip_x);
    assert!(!tilemap.cells[0].flip_y);
    assert!(tilemap.cells[0].diagonal_flip);
}

#[test]
fn rejects_tile_id_outside_the_sparse_tileset() {
    let error = decode_document(&tilemap_fixture(3)).unwrap_err();
    assert!(matches!(error, AsepriteError::Invalid { .. }));
    assert!(error.to_string().contains("outside tileset 7"));
}

#[test]
fn linked_cel_must_reference_an_existing_previous_cel() {
    let bytes = fixture(&[0x2004, 0x2005], |chunk_type| match chunk_type {
        0x2004 => layer_payload("Layer"),
        0x2005 => linked_cel_payload(0),
        _ => unreachable!(),
    });
    let error = decode_document(&bytes).unwrap_err();
    assert!(matches!(error, AsepriteError::Invalid { .. }));
    assert!(error.to_string().contains("non-previous frame"));
}

#[test]
fn unknown_chunks_are_hard_errors() {
    let bytes = fixture(&[0x7fff], |_| Vec::new());
    let error = decode_document(&bytes).unwrap_err();
    assert!(matches!(error, AsepriteError::Unsupported { .. }));
    assert!(error.to_string().contains("unknown chunk type"));
}

#[test]
fn ignored_word_chunk_count_is_never_used() {
    let mut bytes = fixture(&[0x2004, 0x2005], |chunk_type| match chunk_type {
        0x2004 => layer_payload("Layer"),
        0x2005 => cel_payload([0, 0, 0, 0]),
        _ => unreachable!(),
    });
    bytes[140..144].copy_from_slice(&0u32.to_le_bytes());
    let error = decode_document(&bytes).unwrap_err();
    assert!(matches!(error, AsepriteError::Invalid { .. }));
    assert!(error.to_string().contains("trailing bytes"));
}

#[test]
fn trailing_chunk_bytes_are_rejected() {
    let bytes = fixture(&[0x2004], |_| {
        let mut payload = layer_payload("Layer");
        payload.push(7);
        payload
    });
    let error = decode_document(&bytes).unwrap_err();
    assert!(matches!(error, AsepriteError::Invalid { .. }));
    assert!(error.to_string().contains("trailing bytes"));
}

fn fixture(chunk_types: &[u16], mut payload_for: impl FnMut(u16) -> Vec<u8>) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&FILE_MAGIC.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&32u16.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&100u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 8]);
    bytes.push(0);
    bytes.extend_from_slice(&[0; 3]);
    bytes.extend_from_slice(&256u16.to_le_bytes());
    bytes.push(1);
    bytes.push(1);
    bytes.extend_from_slice(&0i16.to_le_bytes());
    bytes.extend_from_slice(&0i16.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 84]);
    assert_eq!(bytes.len(), HEADER_SIZE);

    let frame_start = bytes.len();
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&FRAME_MAGIC.to_le_bytes());
    bytes.extend_from_slice(&(chunk_types.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&100u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 2]);
    bytes.extend_from_slice(&(chunk_types.len() as u32).to_le_bytes());
    for chunk_type in chunk_types {
        let payload = payload_for(*chunk_type);
        bytes.extend_from_slice(&((payload.len() + CHUNK_HEADER_SIZE) as u32).to_le_bytes());
        bytes.extend_from_slice(&chunk_type.to_le_bytes());
        bytes.extend_from_slice(&payload);
    }
    let frame_size = (bytes.len() - frame_start) as u32;
    bytes[frame_start..frame_start + 4].copy_from_slice(&frame_size.to_le_bytes());
    let file_size = bytes.len() as u32;
    bytes[0..4].copy_from_slice(&file_size.to_le_bytes());
    bytes
}

fn layer_payload(name: &str) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.push(255);
    payload.extend_from_slice(&[0; 3]);
    push_string(&mut payload, name);
    payload
}

fn reference_layer_payload(name: &str) -> Vec<u8> {
    let mut payload = layer_payload(name);
    payload[0..2].copy_from_slice(&65u16.to_le_bytes());
    payload
}

fn cel_payload(rgba: [u8; 4]) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&0i16.to_le_bytes());
    payload.extend_from_slice(&0i16.to_le_bytes());
    payload.push(255);
    payload.extend_from_slice(&2u16.to_le_bytes());
    payload.extend_from_slice(&0i16.to_le_bytes());
    payload.extend_from_slice(&[0; 5]);
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&rgba).unwrap();
    payload.extend_from_slice(&encoder.finish().unwrap());
    payload
}

fn raw_cel_payload(rgba: [u8; 4]) -> Vec<u8> {
    let mut payload = cel_header(0);
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&rgba);
    payload
}

fn linked_cel_payload(frame: u16) -> Vec<u8> {
    let mut payload = cel_header(1);
    payload.extend_from_slice(&frame.to_le_bytes());
    payload
}

fn cel_header(cel_type: u16) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&0i16.to_le_bytes());
    payload.extend_from_slice(&0i16.to_le_bytes());
    payload.push(255);
    payload.extend_from_slice(&cel_type.to_le_bytes());
    payload.extend_from_slice(&0i16.to_le_bytes());
    payload.extend_from_slice(&[0; 5]);
    payload
}

fn cel_extra_payload() -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&1u32.to_le_bytes());
    payload.extend_from_slice(&0i32.to_le_bytes());
    payload.extend_from_slice(&0i32.to_le_bytes());
    payload.extend_from_slice(&65_536i32.to_le_bytes());
    payload.extend_from_slice(&65_536i32.to_le_bytes());
    payload.extend_from_slice(&[0; 16]);
    payload
}

fn color_profile_payload(profile_type: u16, flags: u16, gamma: i32) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&profile_type.to_le_bytes());
    payload.extend_from_slice(&flags.to_le_bytes());
    payload.extend_from_slice(&gamma.to_le_bytes());
    payload.extend_from_slice(&[0; 8]);
    payload
}

fn palette_payload(rgba: [u8; 4]) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&1u32.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&[0; 8]);
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&rgba);
    payload
}

fn compact_palette_payload(rgb: [u8; 3]) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.push(0);
    payload.push(1);
    payload.extend_from_slice(&rgb);
    payload
}

fn user_text_payload(text: &str) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&1u32.to_le_bytes());
    push_string(&mut payload, text);
    payload
}

fn tilemap_fixture(tile_id: u32) -> Vec<u8> {
    fixture(&[0x2023, 0x2004, 0x2005], |chunk_type| match chunk_type {
        0x2023 => tileset_payload(),
        0x2004 => tilemap_layer_payload(),
        0x2005 => tilemap_cel_payload(tile_id),
        _ => unreachable!(),
    })
}

fn tileset_payload() -> Vec<u8> {
    let pixels = [0, 0, 0, 0, 20, 40, 60, 255, 80, 100, 120, 255];
    let compressed = zlib(&pixels);
    let mut payload = Vec::new();
    payload.extend_from_slice(&7u32.to_le_bytes());
    payload.extend_from_slice(&6u32.to_le_bytes());
    payload.extend_from_slice(&3u32.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1i16.to_le_bytes());
    payload.extend_from_slice(&[0; 14]);
    push_string(&mut payload, "Sparse");
    payload.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    payload.extend_from_slice(&compressed);
    payload
}

fn tilemap_layer_payload() -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&2u16.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.push(255);
    payload.extend_from_slice(&[0; 3]);
    push_string(&mut payload, "Tiles");
    payload.extend_from_slice(&7u32.to_le_bytes());
    payload
}

fn tilemap_cel_payload(tile_id: u32) -> Vec<u8> {
    let mut payload = cel_header(3);
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&32u16.to_le_bytes());
    payload.extend_from_slice(&0x0000_ff00u32.to_le_bytes());
    payload.extend_from_slice(&1u32.to_le_bytes());
    payload.extend_from_slice(&2u32.to_le_bytes());
    payload.extend_from_slice(&4u32.to_le_bytes());
    payload.extend_from_slice(&[0; 10]);
    let raw = (tile_id << 8) | 1 | 4;
    payload.extend_from_slice(&zlib(&raw.to_le_bytes()));
    payload
}

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn tags_payload() -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&4u16.to_le_bytes());
    payload.extend_from_slice(&[0; 8]);
    for direction in 0..4u8 {
        payload.extend_from_slice(&0u16.to_le_bytes());
        payload.extend_from_slice(&0u16.to_le_bytes());
        payload.push(direction);
        payload.extend_from_slice(&(u16::from(direction) + 1).to_le_bytes());
        payload.extend_from_slice(&[0; 6]);
        payload.extend_from_slice(&[0; 4]);
        push_string(&mut payload, &format!("tag-{direction}"));
    }
    payload
}

fn push_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(&(value.len() as u16).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
}
