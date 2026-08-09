fn small_tile_with_mips() -> TerrainTileData {
    let resolution = 8;
    let heightmap: Vec<u8> = (0u8..64)
        .flat_map(|value| [value, value.wrapping_add(0x10)])
        .collect();
    TerrainTileData {
        coord: UVec2::new(1, 2),
        heightmap_mips: build_heightmap_mips(
            &heightmap,
            resolution,
            HeightmapFormat::R16Unorm,
        )
        .unwrap(),
        heightmap,
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0; (resolution * resolution) as usize],
        normal_map: vec![0x80; (resolution * resolution * 4) as usize],
    }
}

#[test]
fn encoded_tile_with_mips_round_trips() {
    let tile = small_tile_with_mips();
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode tile");
    let decoded = decode_tile(&bytes).expect("decode tile");
    assert_eq!(decoded, tile);
    assert_eq!(decoded.heightmap_mips.len(), 3);
    assert_eq!(decoded.heightmap_mip(0).map(<[u8]>::len), Some(8 * 8 * 2));
    assert_eq!(decoded.heightmap_mip(1).map(<[u8]>::len), Some(4 * 4 * 2));
    assert_eq!(decoded.heightmap_mip(2).map(<[u8]>::len), Some(2 * 2 * 2));
    assert_eq!(decoded.heightmap_mip(3).map(<[u8]>::len), Some(2));
}

#[test]
fn encode_rejects_missing_mips() {
    let mut tile = small_tile_with_mips();
    tile.heightmap_mips.clear();
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("complete mip chain must be required");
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
    tile.heightmap_mips[0].truncate(1);
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("mip length must be enforced");
    assert!(matches!(
        error,
        TileBlobError::PayloadLengthMismatch {
            label: "heightmap_mip",
            ..
        }
    ));
}

#[test]
fn raw_mip_count_past_maximum_is_rejected() {
    let mut raw = RawTerrainTileData::from(small_tile_with_mips());
    raw.heightmap_mips = vec![Vec::new(); MAX_MIP_LEVELS];
    let error = TerrainTileData::try_from(raw).expect_err("mip cap must be enforced");
    assert!(matches!(error, TileBlobError::TooManyMipLevels(17)));
}

#[test]
fn mip_resolution_halves_with_floor_of_one() {
    assert_eq!(mip_resolution(8, 0), 8);
    assert_eq!(mip_resolution(8, 1), 4);
    assert_eq!(mip_resolution(8, 2), 2);
    assert_eq!(mip_resolution(8, 3), 1);
    assert_eq!(mip_resolution(8, 4), 1);
    assert_eq!(mip_resolution(8, 32), 1);
    assert_eq!(mip_resolution(5, 1), 2);
    assert_eq!(mip_resolution(5, 2), 1);
}

#[test]
fn downsample_r16_box_averages_2x2_blocks() {
    let resolution = 4;
    let mut bytes = vec![0; (resolution * resolution * 2) as usize];
    for index in 0..(resolution * resolution) {
        let value = (index * 10) as u16;
        let offset = index as usize * 2;
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    let mip = downsample_heightmap_mip(&bytes, resolution, 1, HeightmapFormat::R16Unorm);
    assert_eq!(mip.len(), 2 * 2 * 2);
    assert_eq!(u16::from_le_bytes([mip[0], mip[1]]), 25);
}

#[test]
fn downsample_r32f_box_averages_2x2_blocks() {
    let resolution = 2;
    let mut bytes = vec![0; (resolution * resolution * 4) as usize];
    for (index, value) in [1.0f32, 2.0, 3.0, 4.0].iter().enumerate() {
        let offset = index * 4;
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    let mip = downsample_heightmap_mip(&bytes, resolution, 1, HeightmapFormat::R32Float);
    let value = f32::from_le_bytes([mip[0], mip[1], mip[2], mip[3]]);
    assert!((value - 2.5).abs() < 1e-6);
}

#[test]
fn encoded_tile_with_normals_round_trips() {
    let mut tile = small_tile();
    let resolution = tile.hole_mask.resolution();
    tile.normal_map.clear();
    for y in 0..resolution {
        for x in 0..resolution {
            tile.normal_map
                .extend_from_slice(&[x as u8, y as u8, (x ^ y) as u8, u8::MAX]);
        }
    }
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode tile");
    let decoded = decode_tile(&bytes).expect("decode tile");
    assert_eq!(decoded, tile);
    assert_eq!(
        decoded.normal_map.len(),
        (resolution * resolution) as usize * NORMAL_MAP_BYTES_PER_TEXEL,
    );
}

#[test]
fn encode_rejects_missing_normals() {
    let mut tile = small_tile();
    tile.normal_map.clear();
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("normal map must be required");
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
    let mut tile = small_tile();
    tile.normal_map.truncate(7);
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("normal-map length must be enforced");
    assert!(matches!(
        error,
        TileBlobError::PayloadLengthMismatch {
            label: "normal_map",
            ..
        }
    ));
}
