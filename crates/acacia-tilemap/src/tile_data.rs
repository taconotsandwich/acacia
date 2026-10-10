//! `TileData` baked asset.
//!
//! The runtime keeps each cell as a packed `u64`, while the typed payload
//! envelope stores empty cells as `None` and occupied cells as a compact tile
//! id and flag byte. The low 32 runtime bits are the tile id; bits 32 through
//! 35 are occupied, horizontal flip, vertical flip, and diagonal flip. All
//! remaining bits are reserved and rejected.

use acacia_binary::typed_payload;
use acacia_core::{Asset, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

const LEGACY_TILE_DATA_MAGIC: &[u8; 8] = b"ACTLDATA";
const OCCUPIED_BIT: u64 = 1 << 32;
const FLIP_HORIZONTAL_BIT: u64 = 1 << 33;
const FLIP_VERTICAL_BIT: u64 = 1 << 34;
const FLIP_DIAGONAL_BIT: u64 = 1 << 35;
const VALID_BITS: u64 =
    u32::MAX as u64 | OCCUPIED_BIT | FLIP_HORIZONTAL_BIT | FLIP_VERTICAL_BIT | FLIP_DIAGONAL_BIT;

#[cfg(feature = "render")]
pub(crate) const GPU_OCCUPIED: u32 = 1 << 3;
#[cfg(feature = "render")]
pub(crate) const GPU_FLIP_HORIZONTAL: u32 = 1;
#[cfg(feature = "render")]
pub(crate) const GPU_FLIP_VERTICAL: u32 = 1 << 1;
#[cfg(feature = "render")]
pub(crate) const GPU_FLIP_DIAGONAL: u32 = 1 << 2;

/// One tilemap cell. Empty cells and occupied cells share this sole runtime
/// representation; occupied cells retain a full `u32` tile id and all three
/// orthogonal tile transform flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct TileCell(u64);

impl TileCell {
    pub const EMPTY: Self = Self(0);

    pub const fn new(tile_id: u32) -> Self {
        Self(tile_id as u64 | OCCUPIED_BIT)
    }

    pub const fn transformed(
        tile_id: u32,
        flip_horizontal: bool,
        flip_vertical: bool,
        flip_diagonal: bool,
    ) -> Self {
        let mut raw = tile_id as u64 | OCCUPIED_BIT;
        if flip_horizontal {
            raw |= FLIP_HORIZONTAL_BIT;
        }
        if flip_vertical {
            raw |= FLIP_VERTICAL_BIT;
        }
        if flip_diagonal {
            raw |= FLIP_DIAGONAL_BIT;
        }
        Self(raw)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn tile_id(self) -> Option<u32> {
        if self.0 & OCCUPIED_BIT == 0 {
            None
        } else {
            Some(self.0 as u32)
        }
    }

    pub const fn flip_horizontal(self) -> bool {
        self.0 & FLIP_HORIZONTAL_BIT != 0
    }

    pub const fn flip_vertical(self) -> bool {
        self.0 & FLIP_VERTICAL_BIT != 0
    }

    pub const fn flip_diagonal(self) -> bool {
        self.0 & FLIP_DIAGONAL_BIT != 0
    }

    /// Transform a source-local point into its displayed position. Coordinates
    /// are normalized to `[0, 1]`; Tiled's required order is diagonal first,
    /// then horizontal, then vertical.
    pub fn transform_point(self, point: [f32; 2]) -> [f32; 2] {
        let [mut x, mut y] = point;
        if self.flip_diagonal() {
            std::mem::swap(&mut x, &mut y);
        }
        if self.flip_horizontal() {
            x = 1.0 - x;
        }
        if self.flip_vertical() {
            y = 1.0 - y;
        }
        [x, y]
    }

    #[cfg(feature = "render")]
    pub(crate) const fn gpu_words(self) -> [u32; 2] {
        let Some(tile_id) = self.tile_id() else {
            return [0, 0];
        };
        let mut flags = GPU_OCCUPIED;
        if self.flip_horizontal() {
            flags |= GPU_FLIP_HORIZONTAL;
        }
        if self.flip_vertical() {
            flags |= GPU_FLIP_VERTICAL;
        }
        if self.flip_diagonal() {
            flags |= GPU_FLIP_DIAGONAL;
        }
        [tile_id, flags]
    }
}

/// A strict decoding failure for the canonical `TileData` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileDataDecodeError {
    message: String,
}

impl std::fmt::Display for TileDataDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TileDataDecodeError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TileDataDecodeErrorKind {
    ReservedBits,
    UnoccupiedData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct TileCellPayload {
    tile_id: u32,
    flags: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct RawTileData {
    tiles: Vec<Option<TileCellPayload>>,
}

/// Decoded row-major tile-grid data. Consumers validate its length against
/// the owning `Tilemap2D`, which carries the grid dimensions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawTileData", into = "RawTileData")]
pub struct TileData {
    pub tiles: Vec<TileCell>,
}

impl TryFrom<RawTileData> for TileData {
    type Error = TileDataDecodeError;

    fn try_from(payload: RawTileData) -> Result<Self, Self::Error> {
        let mut tiles = Vec::with_capacity(payload.tiles.len());
        for (index, payload_cell) in payload.tiles.into_iter().enumerate() {
            let raw = payload_cell.map_or(0, |cell| {
                u64::from(cell.tile_id) | (u64::from(cell.flags) << 32)
            });
            let error_kind = if raw & !VALID_BITS != 0 {
                Some(TileDataDecodeErrorKind::ReservedBits)
            } else if raw & OCCUPIED_BIT == 0 && raw != 0 {
                Some(TileDataDecodeErrorKind::UnoccupiedData)
            } else {
                None
            };
            if let Some(kind) = error_kind {
                let reason = match kind {
                    TileDataDecodeErrorKind::ReservedBits => "sets reserved bits",
                    TileDataDecodeErrorKind::UnoccupiedData => {
                        "contains tile data or transforms without the occupied bit"
                    }
                };
                return Err(decode_error(format!(
                    "TileData cell {index} {reason}: {raw:#018x}"
                )));
            }
            tiles.push(TileCell(raw));
        }
        Ok(Self { tiles })
    }
}

impl From<TileData> for RawTileData {
    fn from(tile_data: TileData) -> Self {
        let tiles = tile_data
            .tiles
            .into_iter()
            .map(|cell| {
                if cell.is_empty() {
                    None
                } else {
                    Some(TileCellPayload {
                        tile_id: cell.0 as u32,
                        flags: (cell.0 >> 32) as u8,
                    })
                }
            })
            .collect();
        Self { tiles }
    }
}

impl TileData {
    pub fn from_tiles(tiles: Vec<TileCell>) -> Self {
        Self { tiles }
    }

    #[cfg(any(feature = "authoring", test))]
    pub fn to_bytes(&self) -> Vec<u8> {
        typed_payload::encode(Self::TYPE_NAME, self)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, TileDataDecodeError> {
        let payload: RawTileData = typed_payload::decode(Self::TYPE_NAME, bytes)
            .map_err(|error| decode_error(error.to_string()))?;
        payload.try_into()
    }
}

fn decode_error(message: impl Into<String>) -> TileDataDecodeError {
    TileDataDecodeError {
        message: message.into(),
    }
}

impl Resource for TileData {}
impl Asset for TileData {
    const TYPE_NAME: &'static str = "acacia.tilemap.tiledata";
}

pub struct TileDataLoader;

impl AssetLoader for TileDataLoader {
    type Asset = TileData;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<TileData, AssetError> {
        if ctx.extension.as_deref() == Some("acaciadata") || bytes.starts_with(b"ATYP") {
            return TileData::from_bytes(bytes)
                .map_err(|error| AssetError::Deserialize(error.to_string()));
        }
        decode_legacy_u16_tile_data(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

fn decode_legacy_u16_tile_data(bytes: &[u8]) -> Result<TileData, TileDataDecodeError> {
    if let Some(cells) = bytes.strip_prefix(LEGACY_TILE_DATA_MAGIC) {
        if !cells.len().is_multiple_of(8) {
            return Err(decode_error(format!(
                "legacy ACTLDATA payload must contain whole u64 cells, got {} bytes",
                cells.len()
            )));
        }
        let tiles = cells
            .as_chunks::<8>()
            .0
            .iter()
            .map(|chunk| {
                let raw = u64::from_le_bytes(*chunk);
                if raw == 0 {
                    None
                } else {
                    Some(TileCellPayload {
                        tile_id: raw as u32,
                        flags: (raw >> 32) as u8,
                    })
                }
            })
            .collect();
        return RawTileData { tiles }.try_into();
    }
    if !bytes.len().is_multiple_of(2) {
        return Err(decode_error(format!(
            "legacy TileData byte stream must contain whole u16 cells, got {} bytes",
            bytes.len()
        )));
    }
    let tiles = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| {
            let tile_id = u16::from_le_bytes(*chunk);
            if tile_id == u16::MAX {
                TileCell::EMPTY
            } else {
                TileCell::new(u32::from(tile_id))
            }
        })
        .collect();
    Ok(TileData { tiles })
}

#[cfg(test)]
#[path = "tests/tile_data/mod.rs"]
mod tests;
