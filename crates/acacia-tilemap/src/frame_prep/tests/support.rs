use acacia_core::AssetId;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use acacia_render2d::TextureAtlas;
use glam::UVec2;

use crate::tile_data::TileCell;
use crate::tilemap::Tilemap;
use crate::tileset::Tileset;

pub(super) fn cell(tile_id: u32) -> TileCell {
    TileCell::new(tile_id)
}

pub(super) fn gpu(tile_id: u32) -> [u32; 2] {
    cell(tile_id).gpu_words()
}

pub(super) fn make_tileset(tile_size: UVec2) -> Tileset {
    Tileset {
        atlas: Handle::<TextureAtlas>::new(AssetId::new()),
        tile_size,
        tiles: Vec::new(),
    }
}

pub(super) struct TestTilesetLoader;

impl AssetLoader for TestTilesetLoader {
    type Asset = Tileset;

    fn load(
        &self,
        _bytes: &[u8],
        _ctx: &mut LoadContext,
    ) -> Result<Tileset, acacia_loader::AssetError> {
        Ok(make_tileset(UVec2::new(16, 16)))
    }

    fn extensions(&self) -> &[&str] {
        &["test-tileset"]
    }
}

pub(super) fn make_atlas(width: u32, height: u32) -> TextureAtlas {
    TextureAtlas {
        width,
        height,
        ..Default::default()
    }
}

pub(super) fn make_tilemap(
    size: UVec2,
    tiles: Vec<TileCell>,
    sort_layer: u8,
    sort_order: i16,
) -> Tilemap {
    Tilemap::with_tiles(
        Handle::<Tileset>::new(AssetId::new()),
        Handle::new(AssetId::new()),
        size,
        sort_layer,
        sort_order,
        tiles,
    )
    .unwrap()
}
