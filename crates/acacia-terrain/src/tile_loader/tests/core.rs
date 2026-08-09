#[test]
fn tile_round_trips_through_encode_and_decode() {
    let tile = small_tile();
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode tile");
    let decoded = decode_tile(&bytes).expect("decode tile");
    assert_eq!(decoded, tile);
}

#[test]
fn tile_with_zero_splatmaps_round_trips() {
    let mut tile = small_tile();
    tile.splatmaps.clear();
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode tile");
    let decoded = decode_tile(&bytes).expect("decode tile");
    assert_eq!(decoded, tile);
}

#[test]
fn r32_float_heightmap_round_trips() {
    let resolution = 4;
    let mut tile = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0xab; (resolution * resolution * 4) as usize],
        heightmap_mips: Vec::new(),
        splatmaps: vec![vec![0xcd; (resolution * resolution * 4) as usize]],
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0xef; (resolution * resolution) as usize],
        normal_map: Vec::new(),
    };
    rebuild_derived_tile_data(
        &mut tile,
        HeightmapFormat::R32Float,
        (0.0, 1.0),
        1.0,
    )
    .expect("derive tile data");
    let bytes = encode_tile(&tile, HeightmapFormat::R32Float).expect("encode tile");
    assert_eq!(decode_tile(&bytes).expect("decode tile"), tile);
}

#[test]
fn tile_with_four_splatmaps_round_trips() {
    let mut tile = small_tile();
    let resolution = tile.hole_mask.resolution();
    tile.splatmaps = (0..4)
        .map(|index| vec![index as u8; (resolution * resolution * 4) as usize])
        .collect();
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode tile");
    assert_eq!(decode_tile(&bytes).expect("decode tile"), tile);
}

#[test]
fn trailing_bytes_are_rejected() {
    let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode tile");
    bytes.extend_from_slice(&[0; 4]);
    let error = decode_tile(&bytes).expect_err("trailing bytes must fail");
    assert_eq!(
        error.to_string(),
        "typed payload: 4 trailing byte(s) after complete payload",
    );
}

#[test]
fn loader_advertises_terrain_tile_extension() {
    assert_eq!(TerrainTileDataLoader.extensions(), &["terrain-tile"]);
}

#[test]
fn loader_records_no_dependencies() {
    let bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode tile");
    let mut context = LoadContext::new(AssetId::new());
    let _ = TerrainTileDataLoader
        .load(&bytes, &mut context)
        .expect("load tile");
    assert!(context.dependencies.is_empty());
}

fn snapshot_tile(resolution: u32, heightmap: Vec<u8>) -> TerrainTileData {
    let heightmap_mips =
        build_heightmap_mips(&heightmap, resolution, HeightmapFormat::R16Unorm)
            .expect("build snapshot mips");
    TerrainTileData {
        coord: UVec2::new(2, 1),
        heightmap,
        heightmap_mips,
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0; (resolution * resolution) as usize],
        normal_map: vec![0x80; (resolution * resolution * 4) as usize],
    }
}

fn encoded_snapshot(tile: &TerrainTileData) -> Vec<u8> {
    let bytes = encode_tile(tile, HeightmapFormat::R16Unorm).expect("encode snapshot tile");
    assert_eq!(decode_tile(&bytes).expect("decode snapshot tile"), *tile);
    bytes
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes
        .chunks(16)
        .map(|chunk| {
            chunk
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn heightmap_chunk_round_trips() {
    let tile = snapshot_tile(4, (0u8..32).collect());
    let bytes = encoded_snapshot(&tile);
    insta::assert_snapshot!("heightmap_chunk_round_trip", hex_bytes(&bytes));
}

#[test]
fn splatmap_chunk_round_trips() {
    let mut tile = snapshot_tile(4, vec![0; 32]);
    tile.splatmaps = vec![
        vec![0x11; 64],
        vec![0x22; 64],
        (0u8..64).collect(),
    ];
    let bytes = encoded_snapshot(&tile);
    insta::assert_snapshot!("splatmap_chunk_round_trip", hex_bytes(&bytes));
}

#[test]
fn hole_mask_chunk_round_trips() {
    let mut tile = snapshot_tile(8, vec![0; 128]);
    tile.hole_mask.set_hole(0, 0, true).unwrap();
    tile.hole_mask.set_hole(7, 7, true).unwrap();
    tile.hole_mask.set_hole(3, 4, true).unwrap();
    let bytes = encoded_snapshot(&tile);
    insta::assert_snapshot!("hole_mask_chunk_round_trip", hex_bytes(&bytes));
}

#[test]
fn detail_chunk_round_trips() {
    let mut tile = snapshot_tile(4, vec![0; 32]);
    tile.detail_density = (0u8..16).collect();
    let bytes = encoded_snapshot(&tile);
    insta::assert_snapshot!("detail_chunk_round_trip", hex_bytes(&bytes));
}

#[test]
fn encoder_rejects_resolution_below_minimum() {
    let mut tile = small_tile();
    tile.hole_mask = HoleMask::new(1);
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("resolution one must fail");
    assert!(matches!(
        error,
        TileBlobError::InvalidResolution { resolution: 1, .. }
    ));
}

#[test]
fn encode_rejects_too_many_splatmaps() {
    let mut tile = small_tile();
    let resolution = tile.hole_mask.resolution();
    tile.splatmaps = (0..5)
        .map(|_| vec![0; (resolution * resolution * 4) as usize])
        .collect();
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("splatmap budget must be enforced");
    assert!(matches!(error, TileBlobError::TooManySplatmaps(5)));
}

#[test]
fn encode_rejects_wrong_heightmap_length_for_format() {
    let mut tile = small_tile();
    tile.heightmap.truncate(7);
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("heightmap length must be enforced");
    assert!(matches!(
        error,
        TileBlobError::PayloadLengthMismatch {
            label: "heightmap",
            ..
        }
    ));
}

#[test]
fn encode_rejects_r16_heightmap_for_r32_parent_format() {
    let error = encode_tile(&small_tile(), HeightmapFormat::R32Float)
        .expect_err("parent format must determine heightmap width");
    assert!(matches!(
        error,
        TileBlobError::PayloadLengthMismatch {
            label: "heightmap",
            ..
        }
    ));
}

#[test]
fn encode_rejects_wrong_splatmap_length() {
    let mut tile = small_tile();
    tile.splatmaps = vec![vec![0; 3]];
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("splatmap length must be enforced");
    assert!(matches!(
        error,
        TileBlobError::PayloadLengthMismatch {
            label: "splatmap",
            ..
        }
    ));
}

#[test]
fn encode_rejects_wrong_detail_length() {
    let mut tile = small_tile();
    tile.detail_density.truncate(1);
    let error = encode_tile(&tile, HeightmapFormat::R16Unorm)
        .expect_err("detail length must be enforced");
    assert!(matches!(
        error,
        TileBlobError::PayloadLengthMismatch {
            label: "detail_density",
            ..
        }
    ));
}

#[test]
fn raw_splatmap_index_must_match_its_position() {
    let mut raw = RawTerrainTileData::from(small_tile());
    raw.splatmaps[0].index = 1;
    let error = TerrainTileData::try_from(raw).expect_err("position mismatch must fail");
    assert!(matches!(
        error,
        TileBlobError::SplatmapIndexMismatch {
            position: 0,
            index: 1,
        }
    ));
}

#[test]
fn every_raw_payload_resolution_is_bounded() {
    let mut heightmap = RawTerrainTileData::from(small_tile());
    heightmap.heightmap_resolution = MAX_RESOLUTION + 1;
    let mut mips = RawTerrainTileData::from(small_tile());
    mips.heightmap_mips_resolution = MAX_RESOLUTION + 1;
    let mut splatmap = RawTerrainTileData::from(small_tile());
    splatmap.splatmaps[0].resolution = MAX_RESOLUTION + 1;
    let mut detail = RawTerrainTileData::from(small_tile());
    detail.detail_density_resolution = MAX_RESOLUTION + 1;
    let mut normal = RawTerrainTileData::from(small_tile());
    normal.normal_map_resolution = MAX_RESOLUTION + 1;

    for raw in [heightmap, mips, splatmap, detail, normal] {
        let error = TerrainTileData::try_from(raw).expect_err("resolution cap must be enforced");
        assert!(matches!(error, TileBlobError::InvalidResolution { .. }));
    }
}

#[test]
fn every_raw_payload_resolution_must_match_heightmap() {
    let mut mips = RawTerrainTileData::from(small_tile());
    mips.heightmap_mips_resolution = 4;
    let mut splatmap = RawTerrainTileData::from(small_tile());
    splatmap.splatmaps[0].resolution = 4;
    let mut hole_mask = RawTerrainTileData::from(small_tile());
    hole_mask.hole_mask = HoleMask::new(4);
    let mut detail = RawTerrainTileData::from(small_tile());
    detail.detail_density_resolution = 4;
    let mut normal = RawTerrainTileData::from(small_tile());
    normal.normal_map_resolution = 4;

    for raw in [mips, splatmap, hole_mask, detail, normal] {
        let error = TerrainTileData::try_from(raw).expect_err("resolution match must be enforced");
        assert!(matches!(
            error,
            TileBlobError::ResolutionMismatch {
                heightmap: 8,
                other: 4,
            }
        ));
    }
}
