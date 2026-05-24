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

const HEIGHTMAP_FORMAT_R16: u8 = 0;
const HEIGHTMAP_FORMAT_R32F: u8 = 1;
const MAX_SPLATMAPS: u32 = 4;

/// Errors produced by [`TerrainTileDataLoader`] and the per-chunk
/// encode/decode helpers in this module.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TileBlobError {
    /// Reached EOF before the expected number of bytes.
    #[error("unexpected EOF: needed {needed} bytes, had {remaining}")]
    UnexpectedEof { needed: usize, remaining: usize },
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
pub fn encode_tile(tile: &TerrainTileData, heightmap_format: HeightmapFormat) -> Vec<u8> {
    let splatmap_count = tile.splatmaps.len() as u32;
    let detail_resolution = detail_resolution_for(tile);

    let mut out = Vec::new();
    out.extend_from_slice(&TILE_MAGIC);
    out.extend_from_slice(&tile.coord.x.to_le_bytes());
    out.extend_from_slice(&tile.coord.y.to_le_bytes());
    out.extend_from_slice(&splatmap_count.to_le_bytes());

    write_heightmap_chunk(
        &mut out,
        tile.hole_mask.resolution(),
        heightmap_format,
        &tile.heightmap,
    );
    for (idx, splat) in tile.splatmaps.iter().enumerate() {
        write_splatmap_chunk(&mut out, tile.hole_mask.resolution(), idx as u8, splat);
    }
    write_hole_mask_chunk(&mut out, &tile.hole_mask);
    write_detail_chunk(&mut out, detail_resolution, &tile.detail_density);
    out
}

/// Decode the slice-2 tile container into a [`TerrainTileData`].
pub fn decode_tile(bytes: &[u8]) -> Result<TerrainTileData, TileBlobError> {
    let mut cursor = Cursor::new(bytes);
    cursor.expect_magic(&TILE_MAGIC)?;
    let coord_x = cursor.read_u32()?;
    let coord_y = cursor.read_u32()?;
    let splatmap_count = cursor.read_u32()?;
    if splatmap_count > MAX_SPLATMAPS {
        return Err(TileBlobError::TooManySplatmaps(splatmap_count));
    }

    let (height_resolution, _format, heightmap) = read_heightmap_chunk(&mut cursor)?;

    let mut splatmaps = Vec::with_capacity(splatmap_count as usize);
    for _ in 0..splatmap_count {
        let (res, _idx, payload) = read_splatmap_chunk(&mut cursor)?;
        if res != height_resolution {
            return Err(TileBlobError::ResolutionMismatch {
                heightmap: height_resolution,
                other: res,
            });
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

    let (_detail_resolution, detail_density) = read_detail_chunk(&mut cursor)?;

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
    let word_count = HoleMask::word_count(resolution);
    let mut bits = Vec::with_capacity(word_count);
    for _ in 0..word_count {
        bits.push(cursor.read_u32()?);
    }
    // word_count is derived from resolution, so the constructor cannot
    // fail here, but `expect` is still a panic — instead, surface the
    // resolution mismatch as a real error.
    HoleMask::from_packed(resolution, bits).ok_or(TileBlobError::ResolutionMismatch {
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
    let payload_len = (resolution as usize).saturating_mul(resolution as usize);
    let payload = cursor.read_bytes(payload_len)?;
    Ok((resolution, payload))
}

fn detail_resolution_for(tile: &TerrainTileData) -> u32 {
    // The detail map shares the heightmap resolution per spec sec 3.
    // Round-trip uses the same value the encoder wrote.
    tile.hole_mask.resolution()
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
        let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm);
        let decoded = decode_tile(&bytes).expect("decode");
        assert_eq!(decoded, tile);
    }

    #[test]
    fn tile_with_zero_splatmaps_round_trips() {
        let mut tile = small_tile();
        tile.splatmaps.clear();
        let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm);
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
        let bytes = encode_tile(&tile, HeightmapFormat::R32Float);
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
        let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm);
        let decoded = decode_tile(&bytes).expect("decode");
        assert_eq!(decoded, tile);
    }

    #[test]
    fn bad_container_magic_is_rejected() {
        let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm);
        bytes[0] = b'X';
        let err = decode_tile(&bytes).expect_err("bad magic must fail");
        assert!(matches!(err, TileBlobError::BadMagic { .. }));
    }

    /// Phase Gate "corrupted heightmap magic" failure-mode test: load a
    /// tile blob with `XXXX` instead of `THGT` and verify a typed error
    /// surfaces rather than a panic or silent miscompile.
    #[test]
    fn corrupted_heightmap_magic_is_rejected() {
        let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm);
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
        let bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm);
        let err = decode_tile(&bytes[..bytes.len() - 10]).expect_err("truncated must fail");
        assert!(matches!(err, TileBlobError::UnexpectedEof { .. }));
    }

    #[test]
    fn unknown_heightmap_format_byte_is_rejected() {
        let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm);
        // THGT chunk lives at TILE_MAGIC + 12 + magic(4) + res(4). The
        // format byte follows the resolution.
        let format_offset = TILE_MAGIC.len() + 12 + 4 + 4;
        bytes[format_offset] = 0x42;
        let err = decode_tile(&bytes).expect_err("unknown format must fail");
        assert!(matches!(err, TileBlobError::UnknownHeightmapFormat(0x42)));
    }

    #[test]
    fn splatmap_count_above_budget_is_rejected() {
        let mut tile = small_tile();
        tile.splatmaps = (0..5).map(|_| vec![0u8; 8 * 8 * 4]).collect();
        let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm);
        let err = decode_tile(&bytes).expect_err("too many splatmaps");
        assert!(matches!(err, TileBlobError::TooManySplatmaps(5)));
    }

    #[test]
    fn trailing_bytes_are_rejected() {
        let mut bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm);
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
        let bytes = encode_tile(&small_tile(), HeightmapFormat::R16Unorm);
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
}
