use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Entity, RectInt, Vector2Int};
use acacia_loader::Handle;
use acacia_render2d::TextureAtlas;
use glam::UVec2;

use crate::tile_data::{TileCell2D, TileData2D};
use crate::tilemap::Tilemap2D;
use crate::tileset::Tileset2D;

pub(super) fn cell(tile_id: u32) -> TileCell2D {
    TileCell2D::new(tile_id)
}

/// The entity the prepared tilemaps of these tests belong to.
pub(super) fn entity() -> Entity {
    Entity::new(1, 0)
}

pub(super) fn make_tileset(tile_size: UVec2) -> Tileset2D {
    crate::engine::tilemap2d::new_tileset_2d(Handle::<TextureAtlas>::new(AssetId::new()), tile_size, Vec::new())
}

pub(super) fn make_atlas(width: u32, height: u32) -> TextureAtlas {
    acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
        width,
        height,
        ..Default::default()
    })
}

pub(super) fn bounds(x: i32, y: i32, width: i32, height: i32) -> RectInt {
    RectInt::new(Vector2Int::new(x, y), Vector2Int::new(width, height))
}

/// Tilemap whose bounds start at cell `(0, 0)` and span `size`.
pub(super) fn make_tilemap(size: UVec2, tiles: Vec<TileCell2D>, sort_layer: u8, sort_order: i16) -> Tilemap2D {
    make_tilemap_in(
        RectInt::new(Vector2Int::ZERO, size.as_ivec2().to_script()),
        tiles,
        sort_layer,
        sort_order,
    )
}

pub(super) fn make_tilemap_in(bounds: RectInt, tiles: Vec<TileCell2D>, sort_layer: u8, sort_order: i16) -> Tilemap2D {
    Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(TileData2D::new(bounds, tiles).unwrap())
        .with_sort_layer(SortLayer::new(sort_layer))
        .with_sort_order(SortOrder::new(sort_order))
}
