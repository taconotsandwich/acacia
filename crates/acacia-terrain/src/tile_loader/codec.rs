// ---------------------------------------------------------------------------
// Tile container encode / decode
// ---------------------------------------------------------------------------

/// Encode a [`TerrainTileData`] to the slice-2 tile container layout.
/// Symmetric with [`decode_tile`].
///
/// The function takes [`HeightmapFormat`] separately because the runtime
/// [`TerrainTileData`] stores raw bytes without an inline format tag —
/// the parent [`crate::TerrainData`] owns the canonical format. The
/// caller (later slices: the upload system, the editor save path) passes
/// the value from the parent asset.
///
/// Returns [`TileBlobError`] when the tile is not encodable:
/// - too many splatmaps (`> 4`)
/// - any payload (heightmap / splatmap / detail density) whose length
///   does not match what the declared resolution and format imply
///
/// These would otherwise produce a bit-stream that [`decode_tile`]
/// rightly rejects, leaving the encoder happy but breaking the
/// round-trip silently.
///
/// # Examples
///
/// ```
/// use acacia_terrain::{HeightmapFormat, HoleMask, TerrainTileData};
/// use acacia_terrain::tile_loader::{decode_tile, encode_tile, rebuild_derived_tile_data};
/// use glam::UVec2;
///
/// let res: u32 = 4;
/// let mut tile = TerrainTileData {
///     coord: UVec2::new(1, 0),
///     heightmap: vec![0u8; (res * res * 2) as usize],
///     heightmap_mips: Vec::new(),
///     splatmaps: vec![vec![0u8; (res * res * 4) as usize]],
///     hole_mask: HoleMask::new(res),
///     detail_density: vec![0u8; (res * res) as usize],
///     normal_map: Vec::new(),
/// };
/// rebuild_derived_tile_data(
///     &mut tile,
///     HeightmapFormat::R16Unorm,
///     (0.0, 1.0),
///     1.0,
/// ).expect("derived data");
/// let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
/// let decoded = decode_tile(&bytes).expect("decode");
/// assert_eq!(decoded, tile);
/// ```
pub fn encode_tile(
    tile: &TerrainTileData,
    heightmap_format: HeightmapFormat,
) -> Result<Vec<u8>, TileBlobError> {
    let resolution = tile.hole_mask.resolution();
    if !(2..=MAX_RESOLUTION).contains(&resolution) {
        return Err(TileBlobError::InvalidResolution {
            resolution,
            min: 2,
            max: MAX_RESOLUTION,
        });
    }
    let splatmap_count = tile.splatmaps.len();
    if splatmap_count > MAX_SPLATMAPS as usize {
        return Err(TileBlobError::TooManySplatmaps(splatmap_count as u32));
    }

    let expected_heightmap = (resolution as usize)
        .saturating_mul(resolution as usize)
        .saturating_mul(heightmap_format.bytes_per_texel());
    if tile.heightmap.len() != expected_heightmap {
        return Err(TileBlobError::PayloadLengthMismatch {
            label: "heightmap",
            resolution,
            expected: expected_heightmap,
            actual: tile.heightmap.len(),
        });
    }
    let expected_splatmap = (resolution as usize)
        .saturating_mul(resolution as usize)
        .saturating_mul(4);
    for (idx, splat) in tile.splatmaps.iter().enumerate() {
        if splat.len() != expected_splatmap {
            let _ = idx; // surfaced via the label below for compactness
            return Err(TileBlobError::PayloadLengthMismatch {
                label: "splatmap",
                resolution,
                expected: expected_splatmap,
                actual: splat.len(),
            });
        }
    }
    let expected_detail = (resolution as usize).saturating_mul(resolution as usize);
    if tile.detail_density.len() != expected_detail {
        return Err(TileBlobError::PayloadLengthMismatch {
            label: "detail_density",
            resolution,
            expected: expected_detail,
            actual: tile.detail_density.len(),
        });
    }
    validate_derived_tile_data(tile, heightmap_format)?;

    let mut out = Vec::new();
    out.extend_from_slice(&TILE_MAGIC);
    out.extend_from_slice(&TERRAIN_TILE_V1.to_le_bytes());
    out.extend_from_slice(&tile.coord.x.to_le_bytes());
    out.extend_from_slice(&tile.coord.y.to_le_bytes());
    out.extend_from_slice(&(splatmap_count as u32).to_le_bytes());
    out.extend_from_slice(&REQUIRED_CHUNK_FLAGS.to_le_bytes());

    write_heightmap_chunk(&mut out, resolution, heightmap_format, &tile.heightmap);
    for (idx, splat) in tile.splatmaps.iter().enumerate() {
        write_splatmap_chunk(&mut out, resolution, idx as u8, splat);
    }
    write_hole_mask_chunk(&mut out, &tile.hole_mask);
    write_detail_chunk(&mut out, resolution, &tile.detail_density);
    write_heightmap_mips_chunk(&mut out, resolution, heightmap_format, &tile.heightmap_mips);
    write_normal_map_chunk(&mut out, resolution, &tile.normal_map);
    Ok(out)
}

/// Resolution of mip `level` for a `base_resolution`-edge heightmap.
/// Each level halves with a floor of `1` so the chain is well-defined
/// even past `log2(base_resolution)`. Level `0` returns the base.
pub fn mip_resolution(base_resolution: u32, level: u32) -> u32 {
    base_resolution.checked_shr(level).unwrap_or(0).max(1)
}

/// Decode the sole v1 tile container into a [`TerrainTileData`].
pub fn decode_tile(bytes: &[u8]) -> Result<TerrainTileData, TileBlobError> {
    let mut cursor = Cursor::new(bytes);
    cursor.expect_magic(&TILE_MAGIC)?;
    let version = cursor.read_u32()?;
    if version != TERRAIN_TILE_V1 {
        return Err(TileBlobError::UnsupportedVersion(version));
    }
    let coord_x = cursor.read_u32()?;
    let coord_y = cursor.read_u32()?;
    let splatmap_count = cursor.read_u32()?;
    if splatmap_count > MAX_SPLATMAPS {
        return Err(TileBlobError::TooManySplatmaps(splatmap_count));
    }
    let chunk_flags = cursor.read_u32()?;
    if chunk_flags != REQUIRED_CHUNK_FLAGS {
        return Err(TileBlobError::InvalidChunkFlags {
            expected: REQUIRED_CHUNK_FLAGS,
            actual: chunk_flags,
        });
    }

    let (height_resolution, height_format, heightmap) = read_heightmap_chunk(&mut cursor)?;

    let mut splatmaps = Vec::with_capacity(splatmap_count as usize);
    for position in 0..splatmap_count {
        let (res, index, payload) = read_splatmap_chunk(&mut cursor)?;
        if res != height_resolution {
            return Err(TileBlobError::ResolutionMismatch {
                heightmap: height_resolution,
                other: res,
            });
        }
        // Splatmaps are stored positionally — the index in the file
        // header must match its slot so round-tripping is order-stable
        // (otherwise an authoring tool emitting indices `[3, 2, 1, 0]`
        // would silently re-index to `[0, 1, 2, 3]` on the next save).
        if u32::from(index) != position {
            return Err(TileBlobError::SplatmapIndexMismatch { position, index });
        }
        splatmaps.push(payload);
    }

    let hole_mask = read_hole_mask_chunk(&mut cursor)?;
    if hole_mask.resolution() != height_resolution {
        return Err(TileBlobError::ResolutionMismatch {
            heightmap: height_resolution,
            other: hole_mask.resolution(),
        });
    }

    let (detail_resolution, detail_density) = read_detail_chunk(&mut cursor)?;
    if detail_resolution != height_resolution {
        return Err(TileBlobError::ResolutionMismatch {
            heightmap: height_resolution,
            other: detail_resolution,
        });
    }

    let heightmap_mips = read_heightmap_mips_chunk(&mut cursor, height_resolution, height_format)?;
    let expected_mip_levels = required_heightmap_mip_count(height_resolution);
    if heightmap_mips.len() != expected_mip_levels {
        return Err(TileBlobError::MipLevelCountMismatch {
            expected: expected_mip_levels,
            actual: heightmap_mips.len(),
        });
    }

    let (normal_resolution, normal_map) = read_normal_map_chunk(&mut cursor)?;
    if normal_resolution != height_resolution {
        return Err(TileBlobError::ResolutionMismatch {
            heightmap: height_resolution,
            other: normal_resolution,
        });
    }

    if !cursor.is_empty() {
        return Err(TileBlobError::TrailingBytes(cursor.remaining()));
    }

    Ok(TerrainTileData {
        coord: UVec2::new(coord_x, coord_y),
        heightmap,
        heightmap_mips,
        splatmaps,
        hole_mask,
        detail_density,
        normal_map,
    })
}
