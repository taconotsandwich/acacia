/// Reject zero / over-budget resolutions. Called at the top of every
/// `read_*_chunk` so untrusted blobs cannot drive multi-gigabyte
/// `Vec::with_capacity` calls or zero-sized payload reads that pass
/// silently downstream.
fn validate_resolution(resolution: u32) -> Result<(), TileBlobError> {
    if !(2..=MAX_RESOLUTION).contains(&resolution) {
        return Err(TileBlobError::InvalidResolution {
            resolution,
            min: 2,
            max: MAX_RESOLUTION,
        });
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Heightmap chunk (THGT)
// ---------------------------------------------------------------------------

/// Encode a heightmap chunk. The payload length must be
/// `resolution * resolution * format.bytes_per_texel()`; the function
/// trusts its caller (the upload system encodes from a validated
/// authoring buffer).
pub fn write_heightmap_chunk(
    out: &mut Vec<u8>,
    resolution: u32,
    format: HeightmapFormat,
    payload: &[u8],
) {
    out.extend_from_slice(&THGT_MAGIC);
    out.extend_from_slice(&resolution.to_le_bytes());
    out.push(heightmap_format_byte(format));
    out.extend_from_slice(payload);
}

/// Decode a heightmap chunk. Returns `(resolution, format, payload)`.
pub fn read_heightmap_chunk(
    cursor: &mut Cursor<'_>,
) -> Result<(u32, HeightmapFormat, Vec<u8>), TileBlobError> {
    cursor.expect_magic(&THGT_MAGIC)?;
    let resolution = cursor.read_u32()?;
    validate_resolution(resolution)?;
    let format_byte = cursor.read_u8()?;
    let format = match format_byte {
        HEIGHTMAP_FORMAT_R16 => HeightmapFormat::R16Unorm,
        HEIGHTMAP_FORMAT_R32F => HeightmapFormat::R32Float,
        other => return Err(TileBlobError::UnknownHeightmapFormat(other)),
    };
    let payload_len = (resolution as usize)
        .saturating_mul(resolution as usize)
        .saturating_mul(format.bytes_per_texel());
    let payload = cursor.read_bytes(payload_len)?;
    Ok((resolution, format, payload))
}

fn heightmap_format_byte(format: HeightmapFormat) -> u8 {
    match format {
        HeightmapFormat::R16Unorm => HEIGHTMAP_FORMAT_R16,
        HeightmapFormat::R32Float => HEIGHTMAP_FORMAT_R32F,
    }
}

// ---------------------------------------------------------------------------
// Splatmap chunk (TSPL)
// ---------------------------------------------------------------------------

/// Encode a splatmap chunk. `payload` is RGBA8 with length
/// `resolution * resolution * 4`.
pub fn write_splatmap_chunk(out: &mut Vec<u8>, resolution: u32, index: u8, payload: &[u8]) {
    out.extend_from_slice(&TSPL_MAGIC);
    out.extend_from_slice(&resolution.to_le_bytes());
    out.push(index);
    out.extend_from_slice(payload);
}

/// Decode a splatmap chunk. Returns `(resolution, splatmap_index, payload)`.
pub fn read_splatmap_chunk(cursor: &mut Cursor<'_>) -> Result<(u32, u8, Vec<u8>), TileBlobError> {
    cursor.expect_magic(&TSPL_MAGIC)?;
    let resolution = cursor.read_u32()?;
    validate_resolution(resolution)?;
    let index = cursor.read_u8()?;
    let payload_len = (resolution as usize)
        .saturating_mul(resolution as usize)
        .saturating_mul(4);
    let payload = cursor.read_bytes(payload_len)?;
    Ok((resolution, index, payload))
}

// ---------------------------------------------------------------------------
// Hole mask chunk (THOL)
// ---------------------------------------------------------------------------

/// Encode a hole-mask chunk.
pub fn write_hole_mask_chunk(out: &mut Vec<u8>, mask: &HoleMask) {
    out.extend_from_slice(&THOL_MAGIC);
    out.extend_from_slice(&mask.resolution().to_le_bytes());
    for word in mask.bits() {
        out.extend_from_slice(&word.to_le_bytes());
    }
}

/// Decode a hole-mask chunk.
pub fn read_hole_mask_chunk(cursor: &mut Cursor<'_>) -> Result<HoleMask, TileBlobError> {
    cursor.expect_magic(&THOL_MAGIC)?;
    let resolution = cursor.read_u32()?;
    validate_resolution(resolution)?;
    let word_count = HoleMask::word_count(resolution);
    let mut bits = Vec::with_capacity(word_count);
    for _ in 0..word_count {
        bits.push(cursor.read_u32()?);
    }
    // word_count is derived from resolution and we just pushed exactly
    // that many words, so from_packed cannot fail here. Map any
    // surprise error (defence against future refactors) to an opaque
    // resolution-mismatch rather than letting the unwrap panic.
    HoleMask::from_packed(resolution, bits).map_err(|_| TileBlobError::ResolutionMismatch {
        heightmap: resolution,
        other: resolution,
    })
}

// ---------------------------------------------------------------------------
// Detail density chunk (TDTL)
// ---------------------------------------------------------------------------

/// Encode a detail-density chunk. `payload` is R8 with length
/// `resolution * resolution`.
pub fn write_detail_chunk(out: &mut Vec<u8>, resolution: u32, payload: &[u8]) {
    out.extend_from_slice(&TDTL_MAGIC);
    out.extend_from_slice(&resolution.to_le_bytes());
    out.extend_from_slice(payload);
}

/// Decode a detail-density chunk.
pub fn read_detail_chunk(cursor: &mut Cursor<'_>) -> Result<(u32, Vec<u8>), TileBlobError> {
    cursor.expect_magic(&TDTL_MAGIC)?;
    let resolution = cursor.read_u32()?;
    validate_resolution(resolution)?;
    let payload_len = (resolution as usize).saturating_mul(resolution as usize);
    let payload = cursor.read_bytes(payload_len)?;
    Ok((resolution, payload))
}

// ---------------------------------------------------------------------------
// Heightmap mip chain chunk (TMIP, required)
// ---------------------------------------------------------------------------

/// Encode the heightmap mip chain. `mips[i]` is mip level `i + 1`
/// (level 0 lives in the base `THGT` chunk). Each entry's resolution
/// is `mip_resolution(base_resolution, level)`.
///
/// Layout: `TMIP | u32 base_resolution | u32 mip_count | u8 format | per-mip payload`.
/// The decoder derives each mip's expected length from the base
/// resolution + mip index so the wire format does not repeat
/// per-mip sizes.
pub fn write_heightmap_mips_chunk(
    out: &mut Vec<u8>,
    base_resolution: u32,
    format: HeightmapFormat,
    mips: &[Vec<u8>],
) {
    out.extend_from_slice(&TMIP_MAGIC);
    out.extend_from_slice(&base_resolution.to_le_bytes());
    out.extend_from_slice(&(mips.len() as u32).to_le_bytes());
    out.push(heightmap_format_byte(format));
    for mip in mips {
        out.extend_from_slice(mip);
    }
}

/// Decode the heightmap mip chain. Validates that the chunk's
/// `base_resolution` and `format` match the parent `THGT` chunk's
/// values; mismatches surface as [`TileBlobError::ResolutionMismatch`]
/// / [`TileBlobError::UnknownHeightmapFormat`].
pub fn read_heightmap_mips_chunk(
    cursor: &mut Cursor<'_>,
    expected_base_resolution: u32,
    expected_format: HeightmapFormat,
) -> Result<Vec<Vec<u8>>, TileBlobError> {
    cursor.expect_magic(&TMIP_MAGIC)?;
    let base_resolution = cursor.read_u32()?;
    validate_resolution(base_resolution)?;
    if base_resolution != expected_base_resolution {
        return Err(TileBlobError::ResolutionMismatch {
            heightmap: expected_base_resolution,
            other: base_resolution,
        });
    }
    let mip_count = cursor.read_u32()?;
    // Mip count is the number of *extra* mip levels past level 0.
    // The total chain (1 + mip_count) must stay within MAX_MIP_LEVELS.
    if mip_count.saturating_add(1) > MAX_MIP_LEVELS {
        return Err(TileBlobError::TooManyMipLevels(mip_count + 1));
    }
    let format_byte = cursor.read_u8()?;
    let format = match format_byte {
        HEIGHTMAP_FORMAT_R16 => HeightmapFormat::R16Unorm,
        HEIGHTMAP_FORMAT_R32F => HeightmapFormat::R32Float,
        other => return Err(TileBlobError::UnknownHeightmapFormat(other)),
    };
    if format != expected_format {
        // A mip chain in a different format than the base would
        // silently mis-render. Surface as UnknownHeightmapFormat
        // since we only have one format-mismatch error variant.
        return Err(TileBlobError::UnknownHeightmapFormat(format_byte));
    }
    let mut mips = Vec::with_capacity(mip_count as usize);
    for idx in 0..mip_count {
        let level = idx + 1;
        let res = mip_resolution(base_resolution, level);
        let payload_len = (res as usize)
            .saturating_mul(res as usize)
            .saturating_mul(format.bytes_per_texel());
        let payload = cursor.read_bytes(payload_len)?;
        mips.push(payload);
    }
    Ok(mips)
}

// ---------------------------------------------------------------------------
// Precomputed normal map chunk (TNRM, required)
// ---------------------------------------------------------------------------

/// Bytes per texel in a `TNRM` payload. RGBA8 — world XYZ packed into
/// the RGB channels (`encoded = normal * 0.5 + 0.5`) with the alpha
/// channel reserved as padding so the runtime can `queue.write_texture`
/// straight into a `Rgba8Unorm` GPU texture without an expansion pass.
pub const NORMAL_MAP_BYTES_PER_TEXEL: usize = 4;

/// Encode a precomputed normal-map chunk. `payload` must be RGBA8 with
/// length `resolution * resolution * 4` — caller validation lives in
/// [`encode_tile`].
///
/// Layout: `TNRM | u32 resolution | resolution^2 * 4 bytes`. The shape
/// mirrors the splatmap chunk (same magic-then-resolution-then-payload
/// preamble) so the decoder reuses the same EOF / resolution-bounds
/// checks. We do not stash a format byte: the shader contract pins the
/// encoding to RGBA8 world-XYZ, and adding an "alternate encoding"
/// variant would require a matching shader change.
pub fn write_normal_map_chunk(out: &mut Vec<u8>, resolution: u32, payload: &[u8]) {
    out.extend_from_slice(&TNRM_MAGIC);
    out.extend_from_slice(&resolution.to_le_bytes());
    out.extend_from_slice(payload);
}

/// Decode a precomputed normal-map chunk. Returns `(resolution, payload)`.
pub fn read_normal_map_chunk(cursor: &mut Cursor<'_>) -> Result<(u32, Vec<u8>), TileBlobError> {
    cursor.expect_magic(&TNRM_MAGIC)?;
    let resolution = cursor.read_u32()?;
    validate_resolution(resolution)?;
    let payload_len = (resolution as usize)
        .saturating_mul(resolution as usize)
        .saturating_mul(NORMAL_MAP_BYTES_PER_TEXEL);
    let payload = cursor.read_bytes(payload_len)?;
    Ok((resolution, payload))
}
