//! `TileData` binary asset.
//!
//! `Tilemap` instances reference their tile grid as a separate binary asset
//! rather than inlining the data into the node TOML. The on-disk format is a
//! flat array of little-endian `u16` values, row-major: the byte stream is
//! `tile_at(0, 0), tile_at(1, 0), ..., tile_at(width - 1, 0), tile_at(0, 1),
//! ...`. The file does not carry width/height — those live on the `Tilemap`
//! component itself.
//!
//! Empty cells are encoded as `EMPTY_TILE` (`0xFFFF`). Any other value `v` is
//! the tile id `Some(v)` indexing into the referenced [`crate::Tileset`].

use acacia_core::{Asset, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

/// Sentinel value in the on-disk binary indicating an empty cell.
pub const EMPTY_TILE: u16 = u16::MAX;

/// Error returned by [`TileData::to_bytes`] when a cell holds the reserved
/// sentinel value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservedTileId {
    pub index: usize,
}

impl std::fmt::Display for ReservedTileId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "tile id {EMPTY_TILE:#x} at cell {} is reserved as the empty-cell sentinel",
            self.index
        )
    }
}

impl std::error::Error for ReservedTileId {}

/// Decoded tile-grid data. The slice is exactly `width * height` cells of the
/// owning `Tilemap`; the loader does not know those dimensions, so consumers
/// validate the length when applying.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TileData {
    pub tiles: Vec<Option<u16>>,
}

impl TileData {
    pub fn from_tiles(tiles: Vec<Option<u16>>) -> Self {
        Self { tiles }
    }

    /// Encode the tile grid back to the on-disk byte stream. Symmetric with
    /// [`TileDataLoader::load`]. Returns [`ReservedTileId`] if any cell holds
    /// `Some(EMPTY_TILE)` — that bit pattern is reserved for empty cells and
    /// must not collide with a real tile id. Tile ids `0..=EMPTY_TILE - 1`
    /// are valid; tilesets must keep within that range.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ReservedTileId> {
        let mut out = Vec::with_capacity(self.tiles.len() * 2);
        for (index, cell) in self.tiles.iter().enumerate() {
            let raw = match cell {
                Some(id) if *id == EMPTY_TILE => return Err(ReservedTileId { index }),
                Some(id) => *id,
                None => EMPTY_TILE,
            };
            out.extend_from_slice(&raw.to_le_bytes());
        }
        Ok(out)
    }
}

impl Resource for TileData {}
impl Asset for TileData {}

/// Loads `.bin` tile grids into [`TileData`].
pub struct TileDataLoader;

impl AssetLoader for TileDataLoader {
    type Asset = TileData;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TileData, AssetError> {
        if !bytes.len().is_multiple_of(2) {
            return Err(AssetError::Deserialize(format!(
                "TileData byte stream must be a whole number of u16 cells, got {} bytes",
                bytes.len()
            )));
        }
        let tiles = bytes
            .chunks_exact(2)
            .map(|chunk| {
                let raw = u16::from_le_bytes([chunk[0], chunk[1]]);
                if raw == EMPTY_TILE {
                    None
                } else {
                    Some(raw)
                }
            })
            .collect();
        Ok(TileData { tiles })
    }

    fn extensions(&self) -> &[&str] {
        &["bin"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    #[test]
    fn empty_byte_stream_decodes_to_empty_tile_data() {
        let mut ctx = LoadContext::new(AssetId::new());
        let data = TileDataLoader.load(&[], &mut ctx).expect("load empty");
        assert!(data.tiles.is_empty());
    }

    #[test]
    fn full_sentinel_decodes_to_none() {
        let bytes = [0xff, 0xff];
        let mut ctx = LoadContext::new(AssetId::new());
        let data = TileDataLoader.load(&bytes, &mut ctx).expect("load");
        assert_eq!(data.tiles, vec![None]);
    }

    #[test]
    fn non_sentinel_decodes_to_some() {
        // Tile id 0, then tile id 7, little-endian.
        let bytes = [0x00, 0x00, 0x07, 0x00];
        let mut ctx = LoadContext::new(AssetId::new());
        let data = TileDataLoader.load(&bytes, &mut ctx).expect("load");
        assert_eq!(data.tiles, vec![Some(0), Some(7)]);
    }

    #[test]
    fn round_trip_through_to_bytes_and_load_preserves_tiles() {
        // Include the maximum legal tile id (`EMPTY_TILE - 1`) so a future
        // off-by-one in the sentinel check is caught.
        let original = TileData {
            tiles: vec![
                Some(0),
                Some(1),
                None,
                Some(42),
                None,
                Some(1000),
                Some(EMPTY_TILE - 1),
            ],
        };
        let bytes = original.to_bytes().expect("encode");
        let mut ctx = LoadContext::new(AssetId::new());
        let decoded = TileDataLoader.load(&bytes, &mut ctx).expect("load");
        assert_eq!(decoded, original);
    }

    #[test]
    fn odd_byte_count_is_rejected() {
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TileDataLoader
            .load(&[0x00], &mut ctx)
            .expect_err("odd byte count must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_records_no_dependencies() {
        let bytes = [0xff, 0xff];
        let mut ctx = LoadContext::new(AssetId::new());
        let _ = TileDataLoader.load(&bytes, &mut ctx).expect("load");
        assert!(ctx.dependencies.is_empty());
    }

    #[test]
    fn loader_advertises_bin_extension() {
        assert_eq!(TileDataLoader.extensions(), &["bin"]);
    }

    #[test]
    fn sentinel_collision_to_bytes_errors_with_offending_index() {
        let data = TileData {
            tiles: vec![Some(0), Some(EMPTY_TILE), Some(1)],
        };
        let err = data
            .to_bytes()
            .expect_err("Some(EMPTY_TILE) must not silently round-trip");
        assert_eq!(err, ReservedTileId { index: 1 });
    }
}
