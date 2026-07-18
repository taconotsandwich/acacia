use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::UVec2;

use crate::data::{HeightmapFormat, TerrainTileData};
use crate::hole_mask::HoleMask;
use crate::MAX_RESOLUTION;

/// Tile container magic ("ACACTILE", 8 bytes).
pub const TILE_MAGIC: [u8; 8] = *b"ACACTILE";
pub const TERRAIN_TILE_V1: u32 = 1;
/// Per-spec heightmap chunk magic.
pub const THGT_MAGIC: [u8; 4] = *b"THGT";
/// Per-spec splatmap chunk magic.
pub const TSPL_MAGIC: [u8; 4] = *b"TSPL";
/// Per-spec hole-mask chunk magic.
pub const THOL_MAGIC: [u8; 4] = *b"THOL";
/// Per-spec detail-density chunk magic.
pub const TDTL_MAGIC: [u8; 4] = *b"TDTL";
/// Required heightmap mip-chain magic. Sits after the `TDTL` chunk and
/// carries the precomputed mip levels (1, 2, ...). Each level's
/// resolution is `base_res >> level`, clamped at 1.
pub const TMIP_MAGIC: [u8; 4] = *b"TMIP";
/// Required precomputed normal-map magic. Sits after `TMIP` and carries
/// a per-vertex world-space normal baked at import time.
pub const TNRM_MAGIC: [u8; 4] = *b"TNRM";

/// Maximum mip levels we are willing to emit / decode for one tile.
/// Caps `base_res >> level` chains so a hostile blob cannot drive an
/// unbounded `Vec::with_capacity`. With a `MAX_RESOLUTION` of 8192,
/// the natural mip chain stops at level 13 — picking `16` leaves
/// headroom without giving a meaningful attack surface.
pub const MAX_MIP_LEVELS: u32 = 16;

const HEIGHTMAP_FORMAT_R16: u8 = 0;
const HEIGHTMAP_FORMAT_R32F: u8 = 1;
const MAX_SPLATMAPS: u32 = 4;
const REQUIRED_MIPS: u32 = 1 << 0;
const REQUIRED_NORMALS: u32 = 1 << 1;
const REQUIRED_CHUNK_FLAGS: u32 = REQUIRED_MIPS | REQUIRED_NORMALS;

/// Errors produced by [`TerrainTileDataLoader`] and the per-chunk
/// encode/decode helpers in this module.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum TileBlobError {
    /// Reached EOF before the expected number of bytes.
    #[error("unexpected EOF: needed {needed} bytes, had {remaining}")]
    UnexpectedEof { needed: usize, remaining: usize },
    /// Tile container version is not the sole supported v1 contract.
    #[error("unsupported terrain tile version: {0}; expected v1")]
    UnsupportedVersion(u32),
    /// Tile container does not declare the exact strict-v1 chunk set.
    #[error("terrain tile chunk flags {actual:#x} do not match required v1 flags {expected:#x}")]
    InvalidChunkFlags { expected: u32, actual: u32 },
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
    #[error("invalid resolution {resolution}: must be in {min}..={max}")]
    InvalidResolution {
        resolution: u32,
        min: u32,
        max: u32,
    },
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
    /// Heightmap mip-chain declared more levels than [`MAX_MIP_LEVELS`]
    /// allows. Protects the decoder from a hostile blob driving
    /// unbounded allocation.
    #[error("heightmap mip count {0} exceeds the {max}-level cap", max = MAX_MIP_LEVELS)]
    TooManyMipLevels(u32),
    /// Strict v1 requires the complete derived mip chain.
    #[error("heightmap mip count {actual} does not match required count {expected}")]
    MipLevelCountMismatch { expected: usize, actual: usize },
    /// A value needed to derive normals was invalid.
    #[error("terrain tile world size must be finite and positive, got {0}")]
    InvalidTileWorldSize(f32),
    /// Normal baking requires a finite increasing parent height range.
    #[error("terrain height range must be finite and increasing, got [{min}, {max}]")]
    InvalidHeightRange { min: f32, max: f32 },
    /// R32 heightmaps must not contain NaN or infinity.
    #[error("terrain height at ({x}, {y}) is not finite")]
    NonFiniteHeight { x: u32, y: u32 },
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
