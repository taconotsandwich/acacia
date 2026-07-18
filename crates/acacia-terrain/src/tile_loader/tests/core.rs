#[test]
fn tile_round_trips_through_encode_and_decode() {
    let tile = small_tile();
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode_tile");
    let decoded = decode_tile(&bytes).expect("decode");
    assert_eq!(decoded, tile);
}

#[test]
fn tile_with_zero_splatmaps_round_trips() {
    let mut tile = small_tile();
    tile.splatmaps.clear();
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode_tile");
    let decoded = decode_tile(&bytes).expect("decode");
    assert_eq!(decoded, tile);
}

#[test]
fn r32_float_heightmap_round_trips() {
    // Separate fixture so the heightmap payload size matches the
    // declared format (4 bytes per texel for R32Float).
    let resolution = 4u32;
    let mut tile = TerrainTileData {
        coord: UVec2::new(0, 0),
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
    .expect("derive fixture data");
    let bytes = encode_tile(&tile, HeightmapFormat::R32Float).expect("encode_tile");
    let decoded = decode_tile(&bytes).expect("decode");
    assert_eq!(decoded, tile);
}

#[test]
fn tile_with_four_splatmaps_round_trips() {
    let mut tile = small_tile();
    let res = tile.hole_mask.resolution();
    tile.splatmaps = (0..4)
        .map(|i| vec![i as u8; (res * res * 4) as usize])
        .collect();
    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode_tile");
    let decoded = decode_tile(&bytes).expect("decode");
    assert_eq!(decoded, tile);
}

#[test]
fn bad_container_magic_is_rejected() {
    let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    bytes[0] = b'X';
    let err = decode_tile(&bytes).expect_err("bad magic must fail");
    assert!(matches!(err, TileBlobError::BadMagic { .. }));
}

#[test]
fn unsupported_container_version_is_rejected() {
    let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    bytes[TILE_MAGIC.len()..TILE_MAGIC.len() + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let err = decode_tile(&bytes).expect_err("unsupported version must fail");
    assert!(matches!(err, TileBlobError::UnsupportedVersion(version) if version == u32::MAX));
}

#[test]
fn noncanonical_chunk_flags_are_rejected() {
    let flags_offset = TILE_MAGIC.len() + 16;
    for actual in [0, REQUIRED_MIPS, REQUIRED_NORMALS, 4] {
        let mut bytes =
            encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
        bytes[flags_offset..flags_offset + 4].copy_from_slice(&actual.to_le_bytes());
        let error = decode_tile(&bytes).expect_err("noncanonical flags must fail");
        assert!(matches!(
            error,
            TileBlobError::InvalidChunkFlags {
                expected: REQUIRED_CHUNK_FLAGS,
                actual: value,
            } if value == actual
        ));
    }
}

/// Phase Gate "corrupted heightmap magic" failure-mode test: load a
/// tile blob with `XXXX` instead of `THGT` and verify a typed error
/// surfaces rather than a panic or silent miscompile.
#[test]
fn corrupted_heightmap_magic_is_rejected() {
    let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    // Version, coordinates, count, and flags occupy 20 bytes after magic.
    let thgt_offset = TILE_MAGIC.len() + 20;
    bytes[thgt_offset..thgt_offset + 4].copy_from_slice(b"XXXX");
    let err = decode_tile(&bytes).expect_err("bad heightmap magic must fail");
    match err {
        TileBlobError::BadMagic { expected, .. } => {
            assert_eq!(expected, &THGT_MAGIC[..]);
        }
        other => panic!("expected BadMagic, got {other:?}"),
    }
}

#[test]
fn truncated_tile_is_rejected() {
    let bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    let err = decode_tile(&bytes[..bytes.len() - 10]).expect_err("truncated must fail");
    assert!(matches!(err, TileBlobError::UnexpectedEof { .. }));
}

#[test]
fn unknown_heightmap_format_byte_is_rejected() {
    let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    // THGT chunk lives at TILE_MAGIC + 20 + magic(4) + res(4). The
    // format byte follows the resolution.
    let format_offset = TILE_MAGIC.len() + 20 + 4 + 4;
    bytes[format_offset] = 0x42;
    let err = decode_tile(&bytes).expect_err("unknown format must fail");
    assert!(matches!(err, TileBlobError::UnknownHeightmapFormat(0x42)));
}

#[test]
fn splatmap_count_above_budget_is_rejected_by_decode() {
    // The strict encoder rejects this at write time (see
    // `encode_rejects_too_many_splatmaps`). This test guards the
    // decode-side budget check independently — a hand-crafted blob
    // that bypasses the encoder must still fail on read.
    let mut bytes = Vec::new();
    write_test_header(&mut bytes, 5, 0);
    let err = decode_tile(&bytes).expect_err("decode budget check");
    assert!(matches!(err, TileBlobError::TooManySplatmaps(5)));
}

#[test]
fn trailing_bytes_are_rejected() {
    let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    bytes.extend_from_slice(&[0u8; 4]);
    let err = decode_tile(&bytes).expect_err("trailing bytes");
    assert!(matches!(err, TileBlobError::TrailingBytes(4)));
}

#[test]
fn loader_advertises_terrain_tile_extension() {
    assert_eq!(TerrainTileDataLoader.extensions(), &["terrain-tile"]);
}

#[test]
fn loader_records_no_dependencies() {
    let bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    let mut ctx = LoadContext::new(AssetId::new());
    let _ = TerrainTileDataLoader.load(&bytes, &mut ctx).expect("load");
    assert!(ctx.dependencies.is_empty());
}

// -----------------------------------------------------------------
// Per-chunk snapshots (Phase Gate "binary tile format round-trip")
// -----------------------------------------------------------------
//
// These verify each chunk format independently. Snapshotting the
// decoded struct fields catches any magic / offset / endianness
// drift without depending on a particular GPU output.

#[test]
fn heightmap_chunk_round_trips() {
    let payload = (0u8..32).collect::<Vec<_>>();
    let mut bytes = Vec::new();
    write_heightmap_chunk(&mut bytes, 4, HeightmapFormat::R16Unorm, &payload);
    let mut cursor = Cursor::new(&bytes);
    let (res, format, decoded) = read_heightmap_chunk(&mut cursor).expect("decode");
    assert!(cursor.is_empty());
    insta::assert_debug_snapshot!("heightmap_chunk_round_trip", (res, format, decoded));
}

#[test]
fn splatmap_chunk_round_trips() {
    let payload = (0u8..64).collect::<Vec<_>>();
    let mut bytes = Vec::new();
    write_splatmap_chunk(&mut bytes, 4, 2, &payload);
    let mut cursor = Cursor::new(&bytes);
    let (res, index, decoded) = read_splatmap_chunk(&mut cursor).expect("decode");
    assert!(cursor.is_empty());
    insta::assert_debug_snapshot!("splatmap_chunk_round_trip", (res, index, decoded));
}

#[test]
fn hole_mask_chunk_round_trips() {
    let mut mask = HoleMask::new(8);
    mask.set_hole(0, 0, true).unwrap();
    mask.set_hole(7, 7, true).unwrap();
    mask.set_hole(3, 4, true).unwrap();
    let mut bytes = Vec::new();
    write_hole_mask_chunk(&mut bytes, &mask);
    let mut cursor = Cursor::new(&bytes);
    let decoded = read_hole_mask_chunk(&mut cursor).expect("decode");
    assert!(cursor.is_empty());
    assert_eq!(decoded, mask);
    insta::assert_debug_snapshot!(
        "hole_mask_chunk_round_trip",
        (decoded.resolution(), decoded.bits().to_vec())
    );
}

#[test]
fn detail_chunk_round_trips() {
    let payload = (0u8..16).collect::<Vec<_>>();
    let mut bytes = Vec::new();
    write_detail_chunk(&mut bytes, 4, &payload);
    let mut cursor = Cursor::new(&bytes);
    let (res, decoded) = read_detail_chunk(&mut cursor).expect("decode");
    assert!(cursor.is_empty());
    insta::assert_debug_snapshot!("detail_chunk_round_trip", (res, decoded));
}

// -----------------------------------------------------------------
// Adversarial coverage: gaps surfaced by the slice-2 post-audit.
// -----------------------------------------------------------------

/// Locate `needle` in `bytes` and overwrite it with `replacement`.
/// Panics if the needle is missing or appears more than once — both
/// indicate a test that drifted from the chunk layout it claims to
/// inspect, not a behaviour we want to silently absorb.
fn corrupt_unique(bytes: &mut [u8], needle: &[u8], replacement: &[u8]) {
    assert_eq!(needle.len(), replacement.len());
    let positions: Vec<usize> = bytes
        .windows(needle.len())
        .enumerate()
        .filter_map(|(idx, win)| (win == needle).then_some(idx))
        .collect();
    assert_eq!(
        positions.len(),
        1,
        "needle {needle:?} occurs {} times; test depends on uniqueness",
        positions.len(),
    );
    let start = positions[0];
    bytes[start..start + replacement.len()].copy_from_slice(replacement);
}

#[test]
fn empty_input_is_rejected() {
    let err = decode_tile(&[]).expect_err("empty input must fail");
    assert!(matches!(err, TileBlobError::UnexpectedEof { .. }));
}

#[test]
fn header_only_input_is_rejected() {
    // ACACTILE + v1 header, with no chunks.
    let mut bytes = Vec::new();
    write_test_header(&mut bytes, 0, REQUIRED_CHUNK_FLAGS);
    let err = decode_tile(&bytes).expect_err("header only must fail");
    // First missing chunk is THGT.
    assert!(matches!(err, TileBlobError::UnexpectedEof { .. }));
}

#[test]
fn corrupted_splatmap_magic_is_rejected() {
    // Single-splatmap fixture so corrupt_unique's uniqueness check
    // applies — the default small_tile has two TSPL chunks.
    let mut tile = small_tile();
    let res = tile.hole_mask.resolution();
    tile.splatmaps = vec![vec![0x11; (res * res * 4) as usize]];
    let mut bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode_tile");
    corrupt_unique(&mut bytes, &TSPL_MAGIC, b"XXXX");
    let err = decode_tile(&bytes).expect_err("bad TSPL magic must fail");
    match err {
        TileBlobError::BadMagic { expected, .. } => assert_eq!(expected, &TSPL_MAGIC[..]),
        other => panic!("expected BadMagic, got {other:?}"),
    }
}

#[test]
fn corrupted_hole_mask_magic_is_rejected() {
    let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    corrupt_unique(&mut bytes, &THOL_MAGIC, b"XXXX");
    let err = decode_tile(&bytes).expect_err("bad THOL magic must fail");
    match err {
        TileBlobError::BadMagic { expected, .. } => assert_eq!(expected, &THOL_MAGIC[..]),
        other => panic!("expected BadMagic, got {other:?}"),
    }
}

#[test]
fn corrupted_detail_magic_is_rejected() {
    let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    corrupt_unique(&mut bytes, &TDTL_MAGIC, b"XXXX");
    let err = decode_tile(&bytes).expect_err("bad TDTL magic must fail");
    match err {
        TileBlobError::BadMagic { expected, .. } => assert_eq!(expected, &TDTL_MAGIC[..]),
        other => panic!("expected BadMagic, got {other:?}"),
    }
}

#[test]
fn truncated_mid_heightmap_payload_is_rejected() {
    let bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    // Stop one byte into the THGT payload to force EOF inside read_bytes.
    let truncated = &bytes[..TILE_MAGIC.len() + 20 + 4 + 4 + 1 + 1];
    let err = decode_tile(truncated).expect_err("mid-payload truncation must fail");
    assert!(matches!(err, TileBlobError::UnexpectedEof { .. }));
}

#[test]
fn encoder_rejects_resolution_below_v1_minimum() {
    let mut tile = small_tile();
    tile.hole_mask = HoleMask::new(1);
    let err = encode_tile(&tile, HeightmapFormat::R16Unorm).expect_err("resolution 1 must fail");
    assert!(matches!(
        err,
        TileBlobError::InvalidResolution { resolution: 1, .. }
    ));
}

#[test]
fn zero_resolution_in_heightmap_chunk_is_rejected() {
    // Hand-roll a THGT header because the encoder rejects this shape.
    let mut bytes = Vec::new();
    write_test_header(&mut bytes, 0, REQUIRED_CHUNK_FLAGS);
    bytes.extend_from_slice(&THGT_MAGIC);
    bytes.extend_from_slice(&0u32.to_le_bytes()); // resolution = 0
    bytes.push(HEIGHTMAP_FORMAT_R16);
    let err = decode_tile(&bytes).expect_err("zero resolution must fail");
    assert!(matches!(
        err,
        TileBlobError::InvalidResolution { resolution: 0, .. }
    ));
}

#[test]
fn absurd_resolution_in_heightmap_chunk_is_rejected() {
    let mut bytes = Vec::new();
    write_test_header(&mut bytes, 0, REQUIRED_CHUNK_FLAGS);
    bytes.extend_from_slice(&THGT_MAGIC);
    bytes.extend_from_slice(&(MAX_RESOLUTION + 1).to_le_bytes());
    bytes.push(HEIGHTMAP_FORMAT_R16);
    let err = decode_tile(&bytes).expect_err("over-budget resolution must fail");
    assert!(matches!(err, TileBlobError::InvalidResolution { .. }));
}

#[test]
fn splatmap_resolution_mismatch_is_rejected() {
    // Build a tile by hand so the splatmap claims a different
    // resolution than the heightmap. encode_tile cannot produce
    // this because it always pulls resolution from hole_mask.
    let res: u32 = 4;
    let mut bytes = Vec::new();
    write_test_header(&mut bytes, 1, REQUIRED_CHUNK_FLAGS);
    write_heightmap_chunk(
        &mut bytes,
        res,
        HeightmapFormat::R16Unorm,
        &vec![0u8; (res * res * 2) as usize],
    );
    // Splatmap at the wrong resolution (8x8 instead of 4x4).
    let wrong_res = 8u32;
    write_splatmap_chunk(
        &mut bytes,
        wrong_res,
        0,
        &vec![0u8; (wrong_res * wrong_res * 4) as usize],
    );
    write_hole_mask_chunk(&mut bytes, &HoleMask::new(res));
    write_detail_chunk(&mut bytes, res, &vec![0u8; (res * res) as usize]);

    let err = decode_tile(&bytes).expect_err("splatmap res mismatch must fail");
    assert!(matches!(
        err,
        TileBlobError::ResolutionMismatch {
            heightmap: 4,
            other: 8,
        }
    ));
}

#[test]
fn hole_mask_resolution_mismatch_is_rejected() {
    let res: u32 = 4;
    let mut bytes = Vec::new();
    write_test_header(&mut bytes, 0, REQUIRED_CHUNK_FLAGS);
    write_heightmap_chunk(
        &mut bytes,
        res,
        HeightmapFormat::R16Unorm,
        &vec![0u8; (res * res * 2) as usize],
    );
    // Hole mask at the wrong resolution.
    write_hole_mask_chunk(&mut bytes, &HoleMask::new(8));
    write_detail_chunk(&mut bytes, res, &vec![0u8; (res * res) as usize]);

    let err = decode_tile(&bytes).expect_err("hole mask res mismatch must fail");
    assert!(matches!(err, TileBlobError::ResolutionMismatch { .. }));
}

#[test]
fn detail_resolution_mismatch_is_rejected() {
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
    // Detail map at the wrong resolution.
    write_detail_chunk(&mut bytes, 8, &[0u8; 64]);

    let err = decode_tile(&bytes).expect_err("detail res mismatch must fail");
    assert!(matches!(err, TileBlobError::ResolutionMismatch { .. }));
}

#[test]
fn out_of_order_splatmap_index_is_rejected() {
    // Encode two splatmaps; manually rewrite the index byte of
    // splatmap 0 to claim it is splatmap 1. Without the index check,
    // decode_tile would silently re-index to [0, 1] on round-trip.
    let mut tile = small_tile();
    let res = tile.hole_mask.resolution();
    tile.splatmaps = vec![
        vec![0x11; (res * res * 4) as usize],
        vec![0x22; (res * res * 4) as usize],
    ];
    let mut bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode_tile");

    // First TSPL chunk's index byte sits at: TILE_MAGIC + 20 +
    // THGT_chunk_len + TSPL_magic(4) + res(4) = 8 + 12 + (4+4+1+128)
    // + 4 + 4 = 165.
    let thgt_payload = (res * res * 2) as usize; // R16
    let first_tspl_index_offset = TILE_MAGIC.len() + 20 + (4 + 4 + 1 + thgt_payload) + 4 + 4;
    bytes[first_tspl_index_offset] = 1;

    let err = decode_tile(&bytes).expect_err("non-sequential splat index must fail");
    assert!(matches!(
        err,
        TileBlobError::SplatmapIndexMismatch {
            position: 0,
            index: 1
        }
    ));
}

#[test]
fn corrupted_thgt_magic_returns_actual_bytes_in_error() {
    // Sanity: the BadMagic error must surface the corrupted bytes,
    // not silently substitute the expected magic, so log/audit
    // pipelines downstream can show what was actually on disk.
    let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
    let thgt_offset = TILE_MAGIC.len() + 20;
    bytes[thgt_offset..thgt_offset + 4].copy_from_slice(b"ZZZZ");
    let err = decode_tile(&bytes).expect_err("bad magic");
    match err {
        TileBlobError::BadMagic { expected, actual } => {
            assert_eq!(expected, &THGT_MAGIC[..]);
            assert_eq!(actual, b"ZZZZ");
        }
        other => panic!("expected BadMagic, got {other:?}"),
    }
}

// -----------------------------------------------------------------
// Encode-side validation (perfection pass)
// -----------------------------------------------------------------

#[test]
fn encode_rejects_too_many_splatmaps() {
    let mut tile = small_tile();
    let res = tile.hole_mask.resolution();
    tile.splatmaps = (0..5)
        .map(|_| vec![0u8; (res * res * 4) as usize])
        .collect();
    let err = encode_tile(&tile, HeightmapFormat::R16Unorm).expect_err("over budget must fail");
    assert!(matches!(err, TileBlobError::TooManySplatmaps(5)));
}

#[test]
fn encode_rejects_wrong_heightmap_length_for_r16() {
    let mut tile = small_tile();
    tile.heightmap = vec![0u8; 7]; // bogus
    let err = encode_tile(&tile, HeightmapFormat::R16Unorm).expect_err("bad len");
    assert!(matches!(
        err,
        TileBlobError::PayloadLengthMismatch {
            label: "heightmap",
            ..
        }
    ));
}

#[test]
fn encode_rejects_r16_heightmap_under_r32_format_tag() {
    // The previous round-trip-was-broken bug: caller passes an
    // R16-sized buffer but tags it as R32Float, encoder used to
    // happily write it and the decoder would fail with EOF on
    // payload read.
    let tile = small_tile();
    let err = encode_tile(&tile, HeightmapFormat::R32Float)
        .expect_err("R16 buffer tagged R32 must fail at encode");
    assert!(matches!(
        err,
        TileBlobError::PayloadLengthMismatch {
            label: "heightmap",
            ..
        }
    ));
}

#[test]
fn encode_rejects_wrong_splatmap_length() {
    let mut tile = small_tile();
    tile.splatmaps = vec![vec![0u8; 3]]; // bogus
    let err = encode_tile(&tile, HeightmapFormat::R16Unorm).expect_err("bad splat len");
    assert!(matches!(
        err,
        TileBlobError::PayloadLengthMismatch {
            label: "splatmap",
            ..
        }
    ));
}

#[test]
fn encode_rejects_wrong_detail_length() {
    let mut tile = small_tile();
    tile.detail_density = vec![0u8; 1]; // bogus
    let err = encode_tile(&tile, HeightmapFormat::R16Unorm).expect_err("bad detail len");
    assert!(matches!(
        err,
        TileBlobError::PayloadLengthMismatch {
            label: "detail_density",
            ..
        }
    ));
}
