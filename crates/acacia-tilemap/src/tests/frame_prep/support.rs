use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_render2d::TextureAtlas;
use glam::{IVec2, UVec2};

use crate::rect_int::RectInt;
use crate::tile_data::TileCell;
use crate::tilemap::Tilemap2D;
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

pub(super) fn make_atlas(width: u32, height: u32) -> TextureAtlas {
    TextureAtlas {
        width,
        height,
        ..Default::default()
    }
}

pub(super) fn bounds(x: i32, y: i32, width: i32, height: i32) -> RectInt {
    RectInt::new(IVec2::new(x, y), IVec2::new(width, height))
}

/// Tilemap whose bounds start at cell `(0, 0)` and span `size`.
pub(super) fn make_tilemap(
    size: UVec2,
    tiles: Vec<TileCell>,
    sort_layer: u8,
    sort_order: i16,
) -> Tilemap2D {
    make_tilemap_in(
        RectInt::new(IVec2::ZERO, size.as_ivec2()),
        tiles,
        sort_layer,
        sort_order,
    )
}

pub(super) fn make_tilemap_in(
    bounds: RectInt,
    tiles: Vec<TileCell>,
    sort_layer: u8,
    sort_order: i16,
) -> Tilemap2D {
    Tilemap2D::with_tiles(
        Handle::<Tileset>::new(AssetId::new()),
        Handle::new(AssetId::new()),
        bounds,
        sort_layer,
        sort_order,
        tiles,
    )
    .unwrap()
}
