//! `TileData` binary asset.
//!
//! A payload starts with the eight-byte `ACTLDATA` magic and then stores one
//! little-endian `u64` per row-major cell. The low 32 bits are the tile id;
//! bits 32 through 35 are occupied, horizontal flip, vertical flip, and
//! diagonal flip. All remaining bits are reserved and rejected.

use acacia_core::{Asset, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

const MAGIC: &[u8; 8] = b"ACTLDATA";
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

    const fn from_raw(raw: u64) -> Result<Self, TileDataDecodeErrorKind> {
        if raw & !VALID_BITS != 0 {
            return Err(TileDataDecodeErrorKind::ReservedBits);
        }
        if raw & OCCUPIED_BIT == 0 && raw != 0 {
            return Err(TileDataDecodeErrorKind::UnoccupiedData);
        }
        Ok(Self(raw))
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

/// Decoded row-major tile-grid data. Consumers validate its length against
/// the owning `Tilemap`, which carries the grid dimensions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TileData {
    pub tiles: Vec<TileCell>,
}

impl TileData {
    pub fn from_tiles(tiles: Vec<TileCell>) -> Self {
        Self { tiles }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(MAGIC.len() + self.tiles.len() * 8);
        out.extend_from_slice(MAGIC);
        for cell in &self.tiles {
            out.extend_from_slice(&cell.0.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, TileDataDecodeError> {
        if !bytes.starts_with(MAGIC) {
            return Err(decode_error(
                "TileData payload has invalid or missing ACTLDATA magic",
            ));
        }
        let cells = &bytes[MAGIC.len()..];
        if !cells.len().is_multiple_of(8) {
            return Err(decode_error(format!(
                "TileData cell payload must be a whole number of 8-byte cells, got {} bytes",
                cells.len()
            )));
        }
        let mut tiles = Vec::with_capacity(cells.len() / 8);
        for (index, chunk) in cells.chunks_exact(8).enumerate() {
            let raw = u64::from_le_bytes(chunk.try_into().expect("eight-byte chunk"));
            let cell = TileCell::from_raw(raw).map_err(|kind| {
                let reason = match kind {
                    TileDataDecodeErrorKind::ReservedBits => "sets reserved bits",
                    TileDataDecodeErrorKind::UnoccupiedData => {
                        "contains tile data or transforms without the occupied bit"
                    }
                };
                decode_error(format!("TileData cell {index} {reason}: {raw:#018x}"))
            })?;
            tiles.push(cell);
        }
        Ok(Self { tiles })
    }
}

fn decode_error(message: impl Into<String>) -> TileDataDecodeError {
    TileDataDecodeError {
        message: message.into(),
    }
}

impl Resource for TileData {}
impl Asset for TileData {}

pub struct TileDataLoader;

impl AssetLoader for TileDataLoader {
    type Asset = TileData;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TileData, AssetError> {
        TileData::from_bytes(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["bin"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    fn load(bytes: &[u8]) -> Result<TileData, AssetError> {
        TileDataLoader.load(bytes, &mut LoadContext::new(AssetId::new()))
    }

    #[test]
    fn empty_tile_data_round_trips() {
        let original = TileData::default();
        assert_eq!(load(&original.to_bytes()).unwrap(), original);
    }

    #[test]
    fn two_byte_cells_are_rejected_even_when_total_length_is_eight() {
        let two_byte_cells = [0x00, 0x00, 0x01, 0x00, 0xff, 0xff, 0x02, 0x00];
        let error = load(&two_byte_cells).expect_err("two-byte payload must fail");
        assert!(error.to_string().contains("ACTLDATA magic"));
    }

    #[test]
    fn all_cell_state_round_trips() {
        let original = TileData::from_tiles(vec![
            TileCell::EMPTY,
            TileCell::new(0),
            TileCell::new(u32::MAX),
            TileCell::transformed(42, true, false, true),
            TileCell::transformed(7, true, true, true),
        ]);
        assert_eq!(load(&original.to_bytes()).unwrap(), original);
    }

    #[test]
    fn partial_cell_is_rejected() {
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&[0; 7]);
        assert!(load(&bytes).is_err());
    }

    #[test]
    fn reserved_bits_are_rejected() {
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&(1u64 << 63).to_le_bytes());
        let error = load(&bytes).expect_err("reserved bit must fail");
        assert!(error.to_string().contains("reserved bits"));
    }

    #[test]
    fn data_on_an_empty_cell_is_rejected() {
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&1u64.to_le_bytes());
        let error = load(&bytes).expect_err("unoccupied data must fail");
        assert!(error.to_string().contains("without the occupied bit"));
    }

    #[test]
    fn transform_order_matches_all_tiled_flag_combinations() {
        let source = [0.2, 0.7];
        let cases = [
            ((false, false, false), [0.2, 0.7]),
            ((true, false, false), [0.8, 0.7]),
            ((false, true, false), [0.2, 0.3]),
            ((true, true, false), [0.8, 0.3]),
            ((false, false, true), [0.7, 0.2]),
            ((true, false, true), [0.3, 0.2]),
            ((false, true, true), [0.7, 0.8]),
            ((true, true, true), [0.3, 0.8]),
        ];
        for ((horizontal, vertical, diagonal), expected) in cases {
            let cell = TileCell::transformed(9, horizontal, vertical, diagonal);
            let actual = cell.transform_point(source);
            assert!((actual[0] - expected[0]).abs() < f32::EPSILON);
            assert!((actual[1] - expected[1]).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn loader_records_no_dependencies() {
        let mut ctx = LoadContext::new(AssetId::new());
        let _ = TileDataLoader
            .load(&TileData::default().to_bytes(), &mut ctx)
            .expect("load");
        assert!(ctx.dependencies.is_empty());
    }

    #[test]
    fn loader_advertises_bin_extension() {
        assert_eq!(TileDataLoader.extensions(), &["bin"]);
    }
}
