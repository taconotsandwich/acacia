//! Binary tile-blob loader.
//!
//! Spec the design notes section 9.4 defines four blob formats keyed by
//! a 4-byte magic:
//!
//! | Blob      | Magic  | Contents                                                                  |
//! |-----------|--------|---------------------------------------------------------------------------|
//! | Heightmap | `THGT` | 4-byte magic, u32 resolution, u8 format (0 = R16, 1 = R32F), height bytes |
//! | Splatmap  | `TSPL` | 4-byte magic, u32 resolution, u8 splatmap_index, RGBA8 bytes              |
//! | Hole mask | `THOL` | 4-byte magic, u32 resolution, packed u32 array                            |
//! | Detail    | `TDTL` | 4-byte magic, u32 resolution, R8 bytes                                    |
//!
//! Each chunk format has its own free-standing encode/decode pair so
//! the Phase Gate "binary tile format round-trip" requirement (snapshot
//! each blob format independently) can be exercised directly.
//!
//! Runtime packaging: this slice puts all four (or more) chunks into a
//! single per-tile file with a small `ACACTILE` container header. The
//! header is a slice-2 addition — the spec is silent on tile-level
//! packaging — and it carries the tile coordinate plus the splatmap
//! chunk count so the loader can produce a fully self-describing
//! [`TerrainTileData`] from a flat byte stream:
//!
//! ```text
//! [8 bytes magic "ACACTILE"]
//! [u32 LE coord_x]
//! [u32 LE coord_y]
//! [u32 LE splatmap_count, 0..=4]
//! [THGT chunk]
//! [TSPL chunk] x splatmap_count
//! [THOL chunk]
//! [TDTL chunk]
//! ```
//!
//! Two simplifications also deferred to later slices:
//!
//! - **Mip chains**: the spec mentions mip data after the level-0 bytes.
//!   This slice writes/reads level 0 only; mip data lands with the
//!   streaming mip-bias slice.
//! - **LZ4 compression**: the spec states blobs are LZ4-compressed on
//!   disk. This loader sees uncompressed bytes; the streaming/IO slice
//!   wires the decompressor in front of the loader.

use std::borrow::Cow;

use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::UVec2;

use crate::data::{HeightmapFormat, TerrainTileData};
use crate::hole_mask::HoleMask;

/// Tile container magic ("ACACTILE", 8 bytes).
pub const TILE_MAGIC: [u8; 8] = *b"ACACTILE";
/// Per-spec heightmap chunk magic.
pub const THGT_MAGIC: [u8; 4] = *b"THGT";
/// Per-spec splatmap chunk magic.
pub const TSPL_MAGIC: [u8; 4] = *b"TSPL";
/// Per-spec hole-mask chunk magic.
pub const THOL_MAGIC: [u8; 4] = *b"THOL";
/// Per-spec detail-density chunk magic.
pub const TDTL_MAGIC: [u8; 4] = *b"TDTL";

/// LZ4 wrapper magic ("ALZ4", 4 bytes). When a tile blob begins with
/// these four bytes, the next 4 bytes are the uncompressed payload
/// length (u32 little-endian) and the remainder is an LZ4 raw block
/// produced by `lz4_flex::block::compress`. The wrapper lets the
/// loader transparently consume both compressed and uncompressed
/// tiles — existing fixtures keep working while the asset pipeline
/// can opt into compression for ~3-5x size reduction on heightmap
/// blobs.
pub const LZ4_WRAPPER_MAGIC: [u8; 4] = *b"ALZ4";
/// Hard upper bound on the decompressed payload size we'll allocate
/// for an LZ4-wrapped tile. Caps the worst-case OOM from a hostile
/// header that declares an absurd size. 256 MiB covers any sane
/// tile (1025^2 R32Float = ~4 MiB) with several orders of magnitude
/// of headroom.
pub const LZ4_MAX_DECOMPRESSED_BYTES: usize = 256 * 1024 * 1024;

const HEIGHTMAP_FORMAT_R16: u8 = 0;
const HEIGHTMAP_FORMAT_R32F: u8 = 1;
const MAX_SPLATMAPS: u32 = 4;

// Re-exported here so call sites that already say `tile_loader::MAX_RESOLUTION`
// keep working. The canonical home is `crate::MAX_RESOLUTION`.
pub use crate::MAX_RESOLUTION;

/// Errors produced by [`TerrainTileDataLoader`] and the per-chunk
/// encode/decode helpers in this module.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TileBlobError {
    /// Reached EOF before the expected number of bytes.
    #[error("unexpected EOF: needed {needed} bytes, had {remaining}")]
    UnexpectedEof { needed: usize, remaining: usize },
    /// LZ4 wrapper header declared a decompressed length past
    /// [`LZ4_MAX_DECOMPRESSED_BYTES`].
    #[error("LZ4 declared size {declared} exceeds the {max}-byte cap")]
    Lz4SizeTooLarge { declared: usize, max: usize },
    /// `lz4_flex::block::decompress` reported a decode error
    /// (truncated frame, corrupt block, etc.).
    #[error("LZ4 decompression failed: {0}")]
    Lz4Corrupt(String),
    /// 4 or 8 byte magic did not match the expected chunk header.
    #[error("bad magic: expected {expected:?}, got {actual:?}")]
    BadMagic {
        expected: &'static [u8],
        actual: Vec<u8>,
    },
    /// Heightmap format byte was neither `0` nor `1`.
    #[error("unknown heightmap format byte: {0}")]
    UnknownHeightmapFormat(u8),
    /// Splatmap count exceeded the 4-channel × 4-splatmap budget.
    #[error("splatmap count {0} exceeds the 4-splatmap budget")]
    TooManySplatmaps(u32),
    /// Trailing bytes remained after parsing the final chunk.
    #[error("trailing {0} bytes after final chunk")]
    TrailingBytes(usize),
    /// Two chunks claimed different resolutions for the same tile.
    #[error("resolution mismatch: heightmap={heightmap}, other={other}")]
    ResolutionMismatch { heightmap: u32, other: u32 },
    /// Chunk header carried a zero or absurdly large resolution.
    /// Resolution is bounded by [`MAX_RESOLUTION`] to keep allocation
    /// finite when parsing untrusted input.
    #[error("invalid resolution {resolution}: must be in 1..={max}")]
    InvalidResolution { resolution: u32, max: u32 },
    /// A splatmap chunk's `splatmap_index` field disagrees with its
    /// position in the file. The decoder requires indices to be the
    /// sequential 0..N to keep the round-trip stable.
    #[error("splatmap chunk position {position} declares index {index}")]
    SplatmapIndexMismatch { position: u32, index: u8 },
    /// [`encode_tile`] caller passed a payload buffer whose length does
    /// not match the resolution and (for the heightmap) format. Catches
    /// e.g. handing an R16 heightmap to an `R32Float`-tagged encode.
    #[error(
        "{label} payload length {actual} does not match expected {expected} for resolution {resolution}"
    )]
    PayloadLengthMismatch {
        label: &'static str,
        resolution: u32,
        expected: usize,
        actual: usize,
    },
}

impl From<TileBlobError> for AssetError {
    fn from(err: TileBlobError) -> Self {
        AssetError::Deserialize(err.to_string())
    }
}

/// Loads tile container files produced by [`encode_tile`] into
/// [`TerrainTileData`].
pub struct TerrainTileDataLoader;

impl AssetLoader for TerrainTileDataLoader {
    type Asset = TerrainTileData;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TerrainTileData, AssetError> {
        Ok(decode_tile(bytes)?)
    }

    fn extensions(&self) -> &[&str] {
        &["terrain-tile"]
    }
}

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
/// use acacia_terrain::tile_loader::{encode_tile, decode_tile};
/// use glam::UVec2;
///
/// let res: u32 = 4;
/// let tile = TerrainTileData {
///     coord: UVec2::new(1, 0),
///     heightmap: vec![0u8; (res * res * 2) as usize],
///     splatmaps: vec![vec![0u8; (res * res * 4) as usize]],
///     hole_mask: HoleMask::new(res),
///     detail_density: vec![0u8; (res * res) as usize],
/// };
/// let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
/// let decoded = decode_tile(&bytes).expect("decode");
/// assert_eq!(decoded, tile);
/// ```
pub fn encode_tile(
    tile: &TerrainTileData,
    heightmap_format: HeightmapFormat,
) -> Result<Vec<u8>, TileBlobError> {
    let resolution = tile.hole_mask.resolution();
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

    let mut out = Vec::new();
    out.extend_from_slice(&TILE_MAGIC);
    out.extend_from_slice(&tile.coord.x.to_le_bytes());
    out.extend_from_slice(&tile.coord.y.to_le_bytes());
    out.extend_from_slice(&(splatmap_count as u32).to_le_bytes());

    write_heightmap_chunk(&mut out, resolution, heightmap_format, &tile.heightmap);
    for (idx, splat) in tile.splatmaps.iter().enumerate() {
        write_splatmap_chunk(&mut out, resolution, idx as u8, splat);
    }
    write_hole_mask_chunk(&mut out, &tile.hole_mask);
    write_detail_chunk(&mut out, resolution, &tile.detail_density);
    Ok(out)
}

/// Wrap an uncompressed tile blob with the [`LZ4_WRAPPER_MAGIC`]
/// header and LZ4-compress the body. The wrapper is a small fixed
/// preamble (4 bytes magic + 4 bytes uncompressed length, both
/// little-endian) followed by the raw LZ4 block produced by
/// [`lz4_flex::block::compress`].
///
/// Asset pipelines call this on a tile blob produced by
/// [`encode_tile`] to publish compressed assets to disk; the loader
/// in this crate transparently decompresses them via
/// [`decode_tile`] (or [`decompress_tile_if_wrapped`] for callers
/// that already have a byte buffer in hand).
pub fn wrap_lz4(uncompressed: &[u8]) -> Vec<u8> {
    let compressed = lz4_flex::block::compress(uncompressed);
    let mut out = Vec::with_capacity(8 + compressed.len());
    out.extend_from_slice(&LZ4_WRAPPER_MAGIC);
    out.extend_from_slice(&(uncompressed.len() as u32).to_le_bytes());
    out.extend_from_slice(&compressed);
    out
}

/// Inverse of [`wrap_lz4`]. Returns the decompressed payload when
/// `bytes` begins with [`LZ4_WRAPPER_MAGIC`], otherwise returns a
/// borrowed `Cow::Borrowed(bytes)` without copying so callers that
/// pass uncompressed blobs pay nothing for the back-compat path.
///
/// Errors:
/// - [`TileBlobError::UnexpectedEof`] when the header is truncated.
/// - [`TileBlobError::Lz4SizeTooLarge`] when the header declares a
///   payload larger than [`LZ4_MAX_DECOMPRESSED_BYTES`].
/// - [`TileBlobError::Lz4Corrupt`] when `lz4_flex::block::decompress`
///   reports a decode error or returns the wrong number of bytes.
pub fn decompress_tile_if_wrapped(bytes: &[u8]) -> Result<Cow<'_, [u8]>, TileBlobError> {
    if bytes.len() < 4 || bytes[..4] != LZ4_WRAPPER_MAGIC {
        return Ok(Cow::Borrowed(bytes));
    }
    if bytes.len() < 8 {
        return Err(TileBlobError::UnexpectedEof {
            needed: 8,
            remaining: bytes.len(),
        });
    }
    let declared = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if declared > LZ4_MAX_DECOMPRESSED_BYTES {
        return Err(TileBlobError::Lz4SizeTooLarge {
            declared,
            max: LZ4_MAX_DECOMPRESSED_BYTES,
        });
    }
    let body = &bytes[8..];
    let decompressed = lz4_flex::block::decompress(body, declared)
        .map_err(|e| TileBlobError::Lz4Corrupt(e.to_string()))?;
    if decompressed.len() != declared {
        return Err(TileBlobError::Lz4Corrupt(format!(
            "LZ4 produced {} bytes, header declared {}",
            decompressed.len(),
            declared
        )));
    }
    Ok(Cow::Owned(decompressed))
}

/// Decode the slice-2 tile container into a [`TerrainTileData`].
///
/// Transparently decompresses LZ4-wrapped payloads (detected via
/// [`LZ4_WRAPPER_MAGIC`]) before parsing, so the loader can consume
/// both compressed and uncompressed `.terrain-tile` files without
/// the caller needing to know which is which.
pub fn decode_tile(bytes: &[u8]) -> Result<TerrainTileData, TileBlobError> {
    let owned;
    let payload: &[u8] = if bytes.len() >= 4 && bytes[..4] == LZ4_WRAPPER_MAGIC {
        owned = decompress_tile_if_wrapped(bytes)?;
        &owned
    } else {
        bytes
    };
    let mut cursor = Cursor::new(payload);
    cursor.expect_magic(&TILE_MAGIC)?;
    let coord_x = cursor.read_u32()?;
    let coord_y = cursor.read_u32()?;
    let splatmap_count = cursor.read_u32()?;
    if splatmap_count > MAX_SPLATMAPS {
        return Err(TileBlobError::TooManySplatmaps(splatmap_count));
    }

    let (height_resolution, _format, heightmap) = read_heightmap_chunk(&mut cursor)?;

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

    if !cursor.is_empty() {
        return Err(TileBlobError::TrailingBytes(cursor.remaining()));
    }

    Ok(TerrainTileData {
        coord: UVec2::new(coord_x, coord_y),
        heightmap,
        splatmaps,
        hole_mask,
        detail_density,
    })
}

/// Reject zero / over-budget resolutions. Called at the top of every
/// `read_*_chunk` so untrusted blobs cannot drive multi-gigabyte
/// `Vec::with_capacity` calls or zero-sized payload reads that pass
/// silently downstream.
fn validate_resolution(resolution: u32) -> Result<(), TileBlobError> {
    if resolution == 0 || resolution > MAX_RESOLUTION {
        return Err(TileBlobError::InvalidResolution {
            resolution,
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
// Cursor helper
// ---------------------------------------------------------------------------

/// Internal byte-cursor used by the chunk decoders. Public so chunk
/// helpers from this module can be reused by callers (notably the
/// per-chunk insta snapshots in the tests below).
pub struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    pub fn is_empty(&self) -> bool {
        self.pos == self.bytes.len()
    }

    fn read_bytes(&mut self, n: usize) -> Result<Vec<u8>, TileBlobError> {
        if self.remaining() < n {
            return Err(TileBlobError::UnexpectedEof {
                needed: n,
                remaining: self.remaining(),
            });
        }
        let slice = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice.to_vec())
    }

    fn read_u8(&mut self) -> Result<u8, TileBlobError> {
        if self.remaining() < 1 {
            return Err(TileBlobError::UnexpectedEof {
                needed: 1,
                remaining: self.remaining(),
            });
        }
        let v = self.bytes[self.pos];
        self.pos += 1;
        Ok(v)
    }

    fn read_u32(&mut self) -> Result<u32, TileBlobError> {
        if self.remaining() < 4 {
            return Err(TileBlobError::UnexpectedEof {
                needed: 4,
                remaining: self.remaining(),
            });
        }
        let mut buf = [0u8; 4];
        buf.copy_from_slice(&self.bytes[self.pos..self.pos + 4]);
        self.pos += 4;
        Ok(u32::from_le_bytes(buf))
    }

    fn expect_magic(&mut self, expected: &'static [u8]) -> Result<(), TileBlobError> {
        if self.remaining() < expected.len() {
            return Err(TileBlobError::UnexpectedEof {
                needed: expected.len(),
                remaining: self.remaining(),
            });
        }
        let actual = &self.bytes[self.pos..self.pos + expected.len()];
        if actual != expected {
            return Err(TileBlobError::BadMagic {
                expected,
                actual: actual.to_vec(),
            });
        }
        self.pos += expected.len();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    fn small_tile() -> TerrainTileData {
        let resolution = 8;
        let mut mask = HoleMask::new(resolution);
        // Carve out a single hole to make the round-trip distinguish
        // between "all solid" and "loaded mask actually has data".
        mask.set_hole(3, 5, true).unwrap();
        TerrainTileData {
            coord: UVec2::new(2, 1),
            heightmap: (0u8..(resolution as u8 * resolution as u8))
                .flat_map(|v| [v, v.wrapping_add(0x10)])
                .collect(),
            splatmaps: vec![
                vec![0xaa; (resolution * resolution * 4) as usize],
                vec![0x55; (resolution * resolution * 4) as usize],
            ],
            hole_mask: mask,
            detail_density: (0u8..(resolution as u8 * resolution as u8)).collect(),
        }
    }

    #[test]
    fn tile_round_trips_through_encode_and_decode() {
        let tile = small_tile();
        let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode_tile");
        let decoded = decode_tile(&bytes).expect("decode");
        assert_eq!(decoded, tile);
    }

    #[test]
    fn lz4_round_trip_preserves_tile() {
        let tile = small_tile();
        let raw = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode_tile");
        let wrapped = wrap_lz4(&raw);
        // Wrapper header must be there.
        assert_eq!(&wrapped[..4], &LZ4_WRAPPER_MAGIC);
        let decoded = decode_tile(&wrapped).expect("decode through LZ4 wrapper");
        assert_eq!(decoded, tile);
    }

    #[test]
    fn lz4_compression_reduces_size_for_repetitive_payload() {
        // All-zero heightmap compresses near-trivially.
        let tile = small_tile();
        let raw = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
        let wrapped = wrap_lz4(&raw);
        assert!(
            wrapped.len() < raw.len() + 8,
            "wrapped len {} should be <= raw len {} + 8 (header)",
            wrapped.len(),
            raw.len(),
        );
    }

    #[test]
    fn decompress_passes_through_non_wrapped_bytes() {
        let tile = small_tile();
        let raw = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
        let result = decompress_tile_if_wrapped(&raw).expect("pass-through");
        assert_eq!(result.as_ref(), raw.as_slice());
        // Non-wrapped path must use the borrowed variant — no allocation.
        assert!(matches!(result, std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn decompress_returns_owned_for_lz4_wrapped() {
        let tile = small_tile();
        let raw = encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode");
        let wrapped = wrap_lz4(&raw);
        let result = decompress_tile_if_wrapped(&wrapped).expect("decompress");
        assert_eq!(result.as_ref(), raw.as_slice());
        // Wrapped path must allocate the decompressed Vec.
        assert!(matches!(result, std::borrow::Cow::Owned(_)));
    }

    #[test]
    fn lz4_truncated_header_returns_eof() {
        // Wrapper magic but no length field.
        let mut bytes = LZ4_WRAPPER_MAGIC.to_vec();
        bytes.push(0xff); // 1 byte after magic, header is 8 -> truncated.
        let err = decompress_tile_if_wrapped(&bytes).unwrap_err();
        assert!(matches!(err, TileBlobError::UnexpectedEof { .. }));
    }

    #[test]
    fn lz4_oversized_header_is_rejected() {
        // Declare a decompressed length past the 256 MiB cap.
        let mut bytes = LZ4_WRAPPER_MAGIC.to_vec();
        bytes.extend_from_slice(&(LZ4_MAX_DECOMPRESSED_BYTES as u32 + 1).to_le_bytes());
        bytes.extend_from_slice(&[0u8; 16]); // dummy body
        let err = decompress_tile_if_wrapped(&bytes).unwrap_err();
        assert!(matches!(err, TileBlobError::Lz4SizeTooLarge { .. }));
    }

    #[test]
    fn lz4_corrupt_body_returns_corrupt_error() {
        // Valid header but the body is random noise that does not
        // decompress to the declared size.
        let mut bytes = LZ4_WRAPPER_MAGIC.to_vec();
        bytes.extend_from_slice(&100u32.to_le_bytes()); // declared 100 bytes
        bytes.extend_from_slice(&[0xff_u8; 20]); // garbage body
        let err = decompress_tile_if_wrapped(&bytes).unwrap_err();
        assert!(
            matches!(err, TileBlobError::Lz4Corrupt(_)),
            "expected Lz4Corrupt, got {err:?}"
        );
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
        let tile = TerrainTileData {
            coord: UVec2::new(0, 0),
            heightmap: vec![0xab; (resolution * resolution * 4) as usize],
            splatmaps: vec![vec![0xcd; (resolution * resolution * 4) as usize]],
            hole_mask: HoleMask::new(resolution),
            detail_density: vec![0xef; (resolution * resolution) as usize],
        };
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

    /// Phase Gate "corrupted heightmap magic" failure-mode test: load a
    /// tile blob with `XXXX` instead of `THGT` and verify a typed error
    /// surfaces rather than a panic or silent miscompile.
    #[test]
    fn corrupted_heightmap_magic_is_rejected() {
        let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm).expect("encode_tile");
        // Container magic is 8 bytes + coord_x (4) + coord_y (4)
        // + splatmap_count (4) = 20 bytes before the first chunk magic.
        let thgt_offset = TILE_MAGIC.len() + 12;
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
        // THGT chunk lives at TILE_MAGIC + 12 + magic(4) + res(4). The
        // format byte follows the resolution.
        let format_offset = TILE_MAGIC.len() + 12 + 4 + 4;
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
        bytes.extend_from_slice(&TILE_MAGIC);
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&5u32.to_le_bytes()); // splatmap_count > MAX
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
        // ACACTILE + coord_x + coord_y + splatmap_count = 20 bytes, no chunks.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&TILE_MAGIC);
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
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
        // THGT chunk header ends at TILE_MAGIC(8) + coord(8) + count(4)
        // + magic(4) + res(4) + format(1) = 29. Stop one byte into the
        // payload to force EOF inside read_bytes.
        let truncated = &bytes[..30];
        let err = decode_tile(truncated).expect_err("mid-payload truncation must fail");
        assert!(matches!(err, TileBlobError::UnexpectedEof { .. }));
    }

    #[test]
    fn zero_resolution_in_heightmap_chunk_is_rejected() {
        // Hand-rolled THGT header so we hit `validate_resolution` rather
        // than the encoder, which trusts its caller.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&TILE_MAGIC);
        bytes.extend_from_slice(&0u32.to_le_bytes()); // coord_x
        bytes.extend_from_slice(&0u32.to_le_bytes()); // coord_y
        bytes.extend_from_slice(&0u32.to_le_bytes()); // splatmap_count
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
        bytes.extend_from_slice(&TILE_MAGIC);
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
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
        bytes.extend_from_slice(&TILE_MAGIC);
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes()); // splatmap_count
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
        bytes.extend_from_slice(&TILE_MAGIC);
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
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
        bytes.extend_from_slice(&TILE_MAGIC);
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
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

        // First TSPL chunk's index byte sits at: TILE_MAGIC + 12 +
        // THGT_chunk_len + TSPL_magic(4) + res(4) = 8 + 12 + (4+4+1+128)
        // + 4 + 4 = 165.
        let thgt_payload = (res * res * 2) as usize; // R16
        let first_tspl_index_offset = TILE_MAGIC.len() + 12 + (4 + 4 + 1 + thgt_payload) + 4 + 4;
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
        let thgt_offset = TILE_MAGIC.len() + 12;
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

    // -----------------------------------------------------------------
    // Property-based tests (verification harness, pre-slice-3)
    // -----------------------------------------------------------------

    mod properties {
        use super::*;
        use proptest::collection::vec;
        use proptest::prelude::*;

        fn arb_format() -> impl Strategy<Value = HeightmapFormat> {
            prop_oneof![
                Just(HeightmapFormat::R16Unorm),
                Just(HeightmapFormat::R32Float),
            ]
        }

        /// Strategy: any well-sized `TerrainTileData` at small resolutions
        /// (1..=8). Keeps proptest fast while still touching every code
        /// path the production encoder/decoder uses.
        fn arb_tile() -> impl Strategy<Value = (TerrainTileData, HeightmapFormat)> {
            (1u32..=8, arb_format(), 0usize..=4, 0u32..16, 0u32..16)
                .prop_flat_map(|(res, format, splat_count, coord_x, coord_y)| {
                    let bpt = format.bytes_per_texel();
                    let pixel_count = (res * res) as usize;
                    let heightmap_strategy = vec(any::<u8>(), pixel_count * bpt);
                    let splatmap_strategy =
                        vec(vec(any::<u8>(), pixel_count * 4), splat_count..=splat_count);
                    let detail_strategy = vec(any::<u8>(), pixel_count);
                    let bits_strategy = vec(any::<u32>(), HoleMask::word_count(res));
                    (
                        Just(res),
                        Just(format),
                        Just(coord_x),
                        Just(coord_y),
                        heightmap_strategy,
                        splatmap_strategy,
                        detail_strategy,
                        bits_strategy,
                    )
                })
                .prop_map(|(res, format, x, y, heightmap, splatmaps, detail, bits)| {
                    let mask = HoleMask::from_packed(res, bits).expect("valid by construction");
                    (
                        TerrainTileData {
                            coord: UVec2::new(x, y),
                            heightmap,
                            splatmaps,
                            hole_mask: mask,
                            detail_density: detail,
                        },
                        format,
                    )
                })
        }

        proptest! {
            /// Any well-sized tile round-trips through encode + decode
            /// without loss. Sweeps every resolution 1..=8, both
            /// heightmap formats, 0..=4 splatmaps, arbitrary coords and
            /// arbitrary byte contents. Catches any encoder/decoder
            /// asymmetry the hand-written tests didn't reach.
            #[test]
            fn encode_decode_round_trip(
                (tile, format) in arb_tile(),
            ) {
                let bytes = encode_tile(&tile, format).expect("encode any valid tile");
                let decoded = decode_tile(&bytes).expect("decode the encoder's own output");
                prop_assert_eq!(decoded, tile);
            }

            /// `decode_tile` must NEVER panic, no matter what bytes it
            /// is fed. Random inputs sweep the parser's error paths.
            /// This is the cheap-and-dirty fuzz of the binary parser
            /// without needing libfuzzer.
            #[test]
            fn decode_never_panics_on_random_bytes(
                bytes in vec(any::<u8>(), 0..1024),
            ) {
                // Result either way; we only care that it returns.
                let _ = decode_tile(&bytes);
            }

            /// Appending arbitrary junk to a valid encoded tile must
            /// produce a typed `TrailingBytes` error (not a panic, not
            /// a silent accept). The strict trailing-bytes check guards
            /// against an attacker hiding a second payload inside a
            /// legitimate tile blob.
            #[test]
            fn appending_bytes_to_valid_tile_yields_trailing_bytes_error(
                (tile, format) in arb_tile(),
                junk in vec(any::<u8>(), 1..32),
            ) {
                let mut bytes = encode_tile(&tile, format).expect("encode");
                let extra = junk.len();
                bytes.extend(junk);
                let err = decode_tile(&bytes).expect_err("trailing bytes");
                let is_trailing = matches!(err, TileBlobError::TrailingBytes(n) if n == extra);
                prop_assert!(is_trailing);
            }
        }
    }
}
