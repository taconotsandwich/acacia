//! `TileData2D` baked asset: a tilemap's cell bounds and the dense cells
//! inside them.
//!
//! The runtime keeps each cell as a packed `u64`, while the typed payload
//! envelope stores empty cells as `None` and occupied cells as a compact tile
//! id and the flag bits above it. The low 32 runtime bits are the tile id;
//! bits 32 through 35 are occupied, horizontal flip, vertical flip, and
//! diagonal flip; bits 36 through 43 are the tint palette index. All
//! remaining bits are reserved and rejected.

use acacia_binary::typed_payload;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Asset, RectInt, Resource, Vector2Int};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::IVec2;
use serde::{Deserialize, Serialize};

const OCCUPIED_BIT: u64 = 1 << 32;
const FLIP_HORIZONTAL_BIT: u64 = 1 << 33;
const FLIP_VERTICAL_BIT: u64 = 1 << 34;
const FLIP_DIAGONAL_BIT: u64 = 1 << 35;
const TINT_SHIFT: u32 = 36;
const TINT_BITS: u64 = (u8::MAX as u64) << TINT_SHIFT;
const VALID_BITS: u64 =
    u32::MAX as u64 | OCCUPIED_BIT | FLIP_HORIZONTAL_BIT | FLIP_VERTICAL_BIT | FLIP_DIAGONAL_BIT | TINT_BITS;

#[cfg(feature = "render")]
pub(crate) const GPU_OCCUPIED: u32 = 1 << 3;
#[cfg(feature = "render")]
pub(crate) const GPU_FLIP_HORIZONTAL: u32 = 1;
#[cfg(feature = "render")]
pub(crate) const GPU_FLIP_VERTICAL: u32 = 1 << 1;
#[cfg(feature = "render")]
pub(crate) const GPU_FLIP_DIAGONAL: u32 = 1 << 2;
/// Where the tint palette index sits in the GPU flags word.
#[cfg(feature = "render")]
pub(crate) const GPU_TINT_SHIFT: u32 = 8;

/// One tilemap cell. Empty cells and occupied cells share this sole runtime
/// representation; occupied cells retain a full `u32` tile id, all three
/// orthogonal tile transform flags and the index of the tint palette color
/// the tile draws with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct TileCell2D(u64);

impl TileCell2D {
    pub const EMPTY: Self = Self(0);

    pub const fn new(tile_id: u32) -> Self {
        Self(tile_id as u64 | OCCUPIED_BIT)
    }

    pub const fn transformed(tile_id: u32, flip_horizontal: bool, flip_vertical: bool, flip_diagonal: bool) -> Self {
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

    /// The index of the tint palette color the tile draws with. Index 0 is
    /// white, the untinted tile; an empty cell reads 0.
    pub const fn tint(self) -> u8 {
        (self.0 >> TINT_SHIFT) as u8
    }

    /// The cell with its tile drawn through tint palette index `tint`. An
    /// empty cell holds no tile to tint, so it stays empty.
    pub const fn with_tint(self, tint: u8) -> Self {
        if self.is_empty() {
            return self;
        }
        Self((self.0 & !TINT_BITS) | ((tint as u64) << TINT_SHIFT))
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
        flags |= (self.tint() as u32) << GPU_TINT_SHIFT;
        [tile_id, flags]
    }
}

/// A strict decoding failure for the canonical `TileData2D` payload.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct TileData2DDecodeError {
    message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TileDataDecodeErrorKind {
    ReservedBits,
    UnoccupiedData,
}

/// An occupied cell as the payload stores it: the tile id, and the cell bits
/// above it shifted down by 32. Postcard writes `flags` as a varint, so an
/// untinted cell's flags take one byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct TileCellPayload {
    tile_id: u32,
    flags: u16,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct RawTileData {
    bounds_min: [i32; 2],
    bounds_size: [i32; 2],
    tiles: Vec<Option<TileCellPayload>>,
}

/// A cell count that does not match the cell bounds it fills.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{actual} tile cells do not fill bounds of {expected} cells")]
pub struct TileDataLenMismatch {
    pub expected: usize,
    pub actual: usize,
}

/// Cell bounds a tile grid cannot take: a [`TileData2D`], or the
/// [`Tilemap2D`](crate::Tilemap2D) that edits one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TilemapBoundsError2D {
    /// Growing `bounds` to hold `cell` overflows `i32`.
    #[error("cell ({}, {}) is too far from tilemap bounds {bounds} to grow them", .cell.x, .cell.y)]
    Overflow { bounds: RectInt, cell: IVec2 },
    /// The dense cells of `bounds` cannot be allocated.
    #[error("cannot allocate the cells of tilemap bounds {bounds}")]
    Allocation { bounds: RectInt },
}

/// Decoded tile-grid data: cell bounds and the row-major cells inside them
/// (x fastest), one per bounds cell.
///
/// It is also the grid a [`Tilemap2D`](crate::Tilemap2D) edits, and a
/// script edits through the managed `TileData2D` codec: setting a tile
/// outside the bounds grows them, and every cell outside them reads as
/// empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawTileData", into = "RawTileData")]
pub struct TileData2D {
    bounds: RectInt,
    tiles: Vec<TileCell2D>,
}

impl TryFrom<RawTileData> for TileData2D {
    type Error = TileData2DDecodeError;

    fn try_from(payload: RawTileData) -> Result<Self, Self::Error> {
        let [x, y] = payload.bounds_min;
        let [width, height] = payload.bounds_size;
        let bounds = RectInt::try_new(Vector2Int::new(x, y), Vector2Int::new(width, height)).ok_or_else(|| {
            decode_error(format!(
                "TileData2D bounds ({x}, {y}, {width}, {height}) are not representable"
            ))
        })?;
        if payload.tiles.len() != bounds.cell_count() {
            return Err(decode_error(format!(
                "TileData2D holds {} cells but its bounds {bounds} hold {}",
                payload.tiles.len(),
                bounds.cell_count()
            )));
        }
        let mut tiles = Vec::with_capacity(payload.tiles.len());
        for (index, payload_cell) in payload.tiles.into_iter().enumerate() {
            let raw = payload_cell.map_or(0, |cell| u64::from(cell.tile_id) | (u64::from(cell.flags) << 32));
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
                        "contains tile data, transforms or a tint without the occupied bit"
                    }
                };
                return Err(decode_error(format!("TileData2D cell {index} {reason}: {raw:#018x}")));
            }
            tiles.push(TileCell2D(raw));
        }
        Ok(Self { bounds, tiles })
    }
}

impl From<TileData2D> for RawTileData {
    fn from(tile_data: TileData2D) -> Self {
        let tiles = tile_data
            .tiles
            .into_iter()
            .map(|cell| {
                if cell.is_empty() {
                    None
                } else {
                    Some(TileCellPayload {
                        tile_id: cell.0 as u32,
                        flags: (cell.0 >> 32) as u16,
                    })
                }
            })
            .collect();
        let (min, size) = (tile_data.bounds.min(), tile_data.bounds.size());
        Self {
            bounds_min: [min.x, min.y],
            bounds_size: [size.x, size.y],
            tiles,
        }
    }
}

impl TileData2D {
    /// Tile data for `bounds`, with `tiles` the row-major cells inside them
    /// (x fastest). Returns [`TileDataLenMismatch`] unless there is exactly
    /// one cell per bounds cell.
    pub fn new(bounds: RectInt, tiles: Vec<TileCell2D>) -> Result<Self, TileDataLenMismatch> {
        if tiles.len() != bounds.cell_count() {
            return Err(TileDataLenMismatch {
                expected: bounds.cell_count(),
                actual: tiles.len(),
            });
        }
        Ok(Self { bounds, tiles })
    }

    pub fn cell_bounds(&self) -> RectInt {
        self.bounds
    }

    pub fn tiles(&self) -> &[TileCell2D] {
        &self.tiles
    }

    /// Tile at `cell`. Cells outside the bounds read as an empty cell.
    pub fn get_tile(&self, cell: IVec2) -> TileCell2D {
        self.bounds
            .index_of(cell.to_script())
            .map_or(TileCell2D::EMPTY, |i| self.tiles[i])
    }

    /// Set the tile at `cell` and report whether the cell changed. A tile
    /// outside the bounds grows them to hold it; clearing a cell outside
    /// them changes nothing. Fails, leaving the data unchanged, only when
    /// the grown bounds cannot be held.
    pub fn set_tile(&mut self, cell: IVec2, tile: TileCell2D) -> Result<bool, TilemapBoundsError2D> {
        if self.bounds.index_of(cell.to_script()).is_none() {
            if tile.is_empty() {
                return Ok(false);
            }
            let bounds = self
                .bounds
                .encapsulate(cell.to_script())
                .ok_or(TilemapBoundsError2D::Overflow {
                    bounds: self.bounds,
                    cell,
                })?;
            self.resize_bounds(bounds)?;
        }
        let i = self
            .bounds
            .index_of(cell.to_script())
            .expect("the bounds hold the cell after growing to it");
        let changed = self.tiles[i] != tile;
        self.tiles[i] = tile;
        Ok(changed)
    }

    /// Change the bounds to `bounds` and report whether they changed,
    /// keeping the cells inside both and dropping the cells outside the new
    /// ones. Fails, leaving the data unchanged, when the new cells cannot be
    /// allocated.
    pub fn resize_bounds(&mut self, bounds: RectInt) -> Result<bool, TilemapBoundsError2D> {
        if bounds == self.bounds {
            return Ok(false);
        }
        let mut tiles = Vec::new();
        tiles
            .try_reserve_exact(bounds.cell_count())
            .map_err(|_| TilemapBoundsError2D::Allocation { bounds })?;
        tiles.extend(bounds.cells().map(|cell| self.get_tile(cell.to_glam())));
        self.bounds = bounds;
        self.tiles = tiles;
        Ok(true)
    }

    /// Shrink the bounds to the smallest rectangle that holds every tile, or
    /// to the empty rectangle at the origin when no cell holds one, and
    /// report whether they changed.
    pub fn compress_bounds(&mut self) -> Result<bool, TilemapBoundsError2D> {
        let used = self
            .bounds
            .cells()
            .zip(&self.tiles)
            .filter(|(_, tile)| !tile.is_empty())
            .fold(RectInt::default(), |used, (cell, _)| {
                used.encapsulate(cell)
                    .expect("a rectangle inside the bounds is representable")
            });
        self.resize_bounds(used)
    }

    pub(crate) fn encode_bytes(&self) -> Result<Vec<u8>, acacia_binary::BinaryError> {
        typed_payload::encode(Self::TYPE_NAME, self)
    }

    pub(crate) fn decode_bytes(bytes: &[u8]) -> Result<Self, TileData2DDecodeError> {
        let payload: RawTileData =
            typed_payload::decode(Self::TYPE_NAME, bytes).map_err(|error| decode_error(error.to_string()))?;
        payload.try_into()
    }
}

fn decode_error(message: impl Into<String>) -> TileData2DDecodeError {
    TileData2DDecodeError {
        message: message.into(),
    }
}

impl Resource for TileData2D {}
impl Asset for TileData2D {
    const TYPE_NAME: &'static str = "acacia.tilemap.tiledata";
}

pub struct TileData2DLoader;

impl AssetLoader for TileData2DLoader {
    type Asset = TileData2D;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TileData2D, AssetError> {
        TileData2D::decode_bytes(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "tests/tile_data/mod.rs"]
mod tests;
