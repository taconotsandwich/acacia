// -----------------------------------------------------------------
// Required heightmap mip chain (TMIP)
// -----------------------------------------------------------------

fn small_tile_with_mips() -> TerrainTileData {
    let resolution = 8u32;
    let base_bytes: Vec<u8> = (0u8..(resolution as u8 * resolution as u8))
        .flat_map(|v| [v, v.wrapping_add(0x10)])
        .collect();
    let mip1 = downsample_heightmap_mip(&base_bytes, resolution, 1, HeightmapFormat::R16Unorm);
    let mip2 = downsample_heightmap_mip(&base_bytes, resolution, 2, HeightmapFormat::R16Unorm);
    let mip3 = downsample_heightmap_mip(&base_bytes, resolution, 3, HeightmapFormat::R16Unorm);
    TerrainTileData {
        coord: UVec2::new(1, 2),
        heightmap: base_bytes,
        heightmap_mips: vec![mip1, mip2, mip3],
        splatmaps: vec![],
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0u8; (resolution * resolution) as usize],
        normal_map: vec![0x80; (resolution * resolution * 4) as usize],
    }
}

#[test]
fn encode_decode_with_mips_roundtrips() {
    let tile = small_tile_with_mips();
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
    let decoded = decode_tile(&bytes).expect("decode");
    assert_eq!(decoded, tile);
    assert_eq!(decoded.heightmap_mips.len(), 3);
    assert_eq!(decoded.heightmap_mip(0).map(|s| s.len()), Some(8 * 8 * 2));
    assert_eq!(decoded.heightmap_mip(1).map(|s| s.len()), Some(4 * 4 * 2));
    assert_eq!(decoded.heightmap_mip(2).map(|s| s.len()), Some(2 * 2 * 2));
    assert_eq!(decoded.heightmap_mip(3).map(|s| s.len()), Some(2));
}

#[test]
fn encode_rejects_missing_mips() {
    let mut tile = small_tile_with_mips();
    tile.heightmap_mips.clear();
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("strict v1 requires a complete mip chain");
    assert!(matches!(
        error,
        TileBlobError::MipLevelCountMismatch {
            expected: 3,
            actual: 0,
        }
    ));
}

#[test]
fn encode_rejects_mip_with_wrong_payload_length() {
    let mut tile = small_tile_with_mips();
    // Corrupt mip 0 (index 0 -> level 1) by truncating to length 1.
    tile.heightmap_mips[0] = vec![0u8; 1];
    let err = encode_tile(&tile, HeightmapFormat::R16Unorm).expect_err("bad mip len");
    assert!(matches!(
        err,
        TileBlobError::PayloadLengthMismatch {
            label: "heightmap_mip",
            ..
        }
    ));
}

#[test]
fn decode_rejects_mip_chunk_with_mismatched_base_resolution() {
    let res: u32 = 4;
    let mut bytes = Vec::new();
    write_test_header(&mut bytes, 0, REQUIRED_CHUNK_FLAGS);
    write_heightmap_chunk(
        &mut bytes,
        res,
        HeightmapFormat::R16Unorm,
        &vec![0u8; (res * res * 2) as usize],
    );
    write_hole_mask_chunk(&mut bytes, &HoleMask::new(res));
    write_detail_chunk(&mut bytes, res, &vec![0u8; (res * res) as usize]);
    // Bogus TMIP chunk with a mismatched base resolution.
    bytes.extend_from_slice(&TMIP_MAGIC);
    bytes.extend_from_slice(&8u32.to_le_bytes()); // wrong base = 8
    bytes.extend_from_slice(&1u32.to_le_bytes()); // 1 mip
    bytes.push(0); // R16
    bytes.extend_from_slice(&[0u8; 4 * 4 * 2]);
    let err = decode_tile(&bytes).expect_err("base mismatch");
    assert!(matches!(err, TileBlobError::ResolutionMismatch { .. }));
}

#[test]
fn decode_rejects_mip_count_past_max() {
    let res: u32 = 4;
    let mut bytes = Vec::new();
    write_test_header(&mut bytes, 0, REQUIRED_CHUNK_FLAGS);
    write_heightmap_chunk(
        &mut bytes,
        res,
        HeightmapFormat::R16Unorm,
        &vec![0u8; (res * res * 2) as usize],
    );
    write_hole_mask_chunk(&mut bytes, &HoleMask::new(res));
    write_detail_chunk(&mut bytes, res, &vec![0u8; (res * res) as usize]);
    bytes.extend_from_slice(&TMIP_MAGIC);
    bytes.extend_from_slice(&res.to_le_bytes());
    bytes.extend_from_slice(&MAX_MIP_LEVELS.to_le_bytes());
    bytes.push(0);
    let err = decode_tile(&bytes).expect_err("over-cap mip count");
    assert!(matches!(err, TileBlobError::TooManyMipLevels(_)));
}

#[test]
fn mip_resolution_halves_with_floor_of_one() {
    assert_eq!(mip_resolution(8, 0), 8);
    assert_eq!(mip_resolution(8, 1), 4);
    assert_eq!(mip_resolution(8, 2), 2);
    assert_eq!(mip_resolution(8, 3), 1);
    // Past log2(8) the chain saturates at 1 instead of underflowing.
    assert_eq!(mip_resolution(8, 4), 1);
    // Excessive shifts (>= u32::BITS) saturate via checked_shr -> 0,
    // then the .max(1) floor brings it back to 1.
    assert_eq!(mip_resolution(8, 32), 1);
    // Odd base resolutions round down (5/2 = 2, then 1).
    assert_eq!(mip_resolution(5, 1), 2);
    assert_eq!(mip_resolution(5, 2), 1);
}

#[test]
fn downsample_r16_box_averages_2x2_blocks() {
    let resolution = 4u32;
    let mut bytes = vec![0u8; (resolution * resolution * 2) as usize];
    for i in 0..(resolution * resolution) {
        let v = (i * 10) as u16;
        let idx = (i as usize) * 2;
        bytes[idx..idx + 2].copy_from_slice(&v.to_le_bytes());
    }
    let mip = downsample_heightmap_mip(&bytes, resolution, 1, HeightmapFormat::R16Unorm);
    assert_eq!(mip.len(), 2 * 2 * 2);
    let m00 = u16::from_le_bytes([mip[0], mip[1]]);
    assert_eq!(m00, 25);
}

#[test]
fn downsample_r32f_box_averages_2x2_blocks() {
    let resolution = 2u32;
    let mut bytes = vec![0u8; (resolution * resolution * 4) as usize];
    for (i, val) in [1.0f32, 2.0, 3.0, 4.0].iter().enumerate() {
        let idx = i * 4;
        bytes[idx..idx + 4].copy_from_slice(&val.to_le_bytes());
    }
    let mip = downsample_heightmap_mip(&bytes, resolution, 1, HeightmapFormat::R32Float);
    let m00 = f32::from_le_bytes([mip[0], mip[1], mip[2], mip[3]]);
    assert!((m00 - 2.5).abs() < 1e-6);
}

// -----------------------------------------------------------------
// Required precomputed normal map chunk (TNRM)
// -----------------------------------------------------------------

fn small_tile_with_normals() -> TerrainTileData {
    let mut tile = small_tile();
    let resolution = tile.hole_mask.resolution();
    // Identifiable RGBA8 pattern: R = x, G = y, B = x ^ y, A = 0xff.
    // Catches any byte-order / row-stride drift on the round-trip.
    let mut payload = Vec::with_capacity((resolution * resolution * 4) as usize);
    for y in 0..resolution {
        for x in 0..resolution {
            payload.push(x as u8);
            payload.push(y as u8);
            payload.push((x ^ y) as u8);
            payload.push(0xff);
        }
    }
    tile.normal_map = payload;
    tile
}

#[test]
fn encode_decode_with_normals_roundtrips() {
    let tile = small_tile_with_normals();
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
    let decoded = decode_tile(&bytes).expect("decode");
    assert_eq!(decoded, tile);
    let res = tile.hole_mask.resolution();
    assert_eq!(
        decoded.normal_map.len(),
        (res * res) as usize * NORMAL_MAP_BYTES_PER_TEXEL,
    );
}

#[test]
fn encode_rejects_missing_normals() {
    let mut tile = small_tile_with_normals();
    tile.normal_map.clear();
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("strict v1 requires baked normals");
    assert!(matches!(
        error,
        TileBlobError::PayloadLengthMismatch {
            label: "normal_map",
            actual: 0,
            ..
        }
    ));
}

#[test]
fn encode_rejects_normals_with_wrong_payload_length() {
    let mut tile = small_tile_with_normals();
    tile.normal_map.truncate(7); // bogus
    let err = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("normal_map length must validate");
    assert!(matches!(
        err,
        TileBlobError::PayloadLengthMismatch {
            label: "normal_map",
            ..
        }
    ));
}

#[test]
fn decode_rejects_normals_with_mismatched_resolution() {
    // Hand-craft a tile with a TNRM chunk whose resolution differs
    // from the heightmap's. The decoder must surface a typed
    // mismatch rather than silently accepting a misaligned blob.
    let res: u32 = 4;
    let mut bytes = Vec::new();
    write_test_header(&mut bytes, 0, REQUIRED_CHUNK_FLAGS);
    let heightmap = vec![0u8; (res * res * 2) as usize];
    write_heightmap_chunk(
        &mut bytes,
        res,
        HeightmapFormat::R16Unorm,
        &heightmap,
    );
    write_hole_mask_chunk(&mut bytes, &HoleMask::new(res));
    write_detail_chunk(&mut bytes, res, &vec![0u8; (res * res) as usize]);
    let mips = build_heightmap_mips(&heightmap, res, HeightmapFormat::R16Unorm).unwrap();
    write_heightmap_mips_chunk(&mut bytes, res, HeightmapFormat::R16Unorm, &mips);
    // Bogus TNRM at wrong resolution (8 vs heightmap's 4).
    let wrong_res = 8u32;
    write_normal_map_chunk(
        &mut bytes,
        wrong_res,
        &vec![0u8; (wrong_res * wrong_res * 4) as usize],
    );
    let err = decode_tile(&bytes).expect_err("normal map res mismatch");
    assert!(matches!(
        err,
        TileBlobError::ResolutionMismatch {
            heightmap: 4,
            other: 8,
        }
    ));
}

#[test]
fn normals_chunk_round_trips_via_helpers() {
    // Independent encode/decode of the chunk pair (no surrounding
    // tile container) so a future drift in the chunk layout fails
    // here before the whole-tile round-trip catches it.
    let resolution = 4u32;
    let payload: Vec<u8> = (0..(resolution * resolution * 4) as u8).collect();
    let mut bytes = Vec::new();
    write_normal_map_chunk(&mut bytes, resolution, &payload);
    let mut cursor = Cursor::new(&bytes);
    let (decoded_res, decoded_payload) = read_normal_map_chunk(&mut cursor).expect("decode");
    assert!(cursor.is_empty());
    assert_eq!(decoded_res, resolution);
    assert_eq!(decoded_payload, payload);
}

#[test]
fn tile_with_both_mips_and_normals_roundtrips() {
    // TNRM comes after TMIP in the layout; this confirms the
    // ordering is preserved end-to-end.
    let mut tile = small_tile_with_mips();
    let resolution = tile.hole_mask.resolution();
    tile.normal_map = vec![0x80u8; (resolution * resolution * 4) as usize];
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
    let decoded = decode_tile(&bytes).expect("decode");
    assert_eq!(decoded, tile);
}
