use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_render2d::{Rect2, TextureAtlas};
use glam::{IVec2, UVec2, Vec2};

use crate::rect_int::RectInt;
use crate::tile_data::{TileCell, TileData};
use crate::tileset::{TileCollision, TileDef};

use super::*;

fn loaded_tileset(collision: Option<TileCollision>) -> Handle<Tileset> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(Tileset {
        atlas: Handle::<TextureAtlas>::new(AssetId::new()),
        tile_size: UVec2::splat(16),
        tiles: vec![TileDef {
            sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
            anchor: None,
            collision,
            navigation: None,
            properties: Default::default(),
            animation: Vec::new(),
        }],
    });
    handle
}

fn tilemap(tileset: Handle<Tileset>) -> Tilemap2D {
    Tilemap2D::with_tiles(
        tileset,
        Handle::<TileData>::new(AssetId::new()),
        RectInt::new(IVec2::ZERO, IVec2::ONE),
        0,
        0,
        vec![TileCell::new(0)],
    )
    .unwrap()
}

#[test]
fn current_state_matches_without_scanning_tiles() {
    let handle = loaded_tileset(Some(TileCollision::Full));
    let map = tilemap(handle.clone());
    let loaded = handle.get().unwrap();
    let state = TilemapColliderState::new(
        map.revision(),
        handle.id(),
        loaded.clone(),
        map.cell_bounds(),
        map.projection(),
        100.0,
    );

    assert!(state.is_current(&map, &loaded, 100.0));
    assert!(!state.is_current(&map, &loaded, 64.0));
}

#[test]
fn tileset_reload_changes_asset_generation_identity() {
    let handle = loaded_tileset(Some(TileCollision::Full));
    let map = tilemap(handle.clone());
    let original = handle.get().unwrap();
    let state = TilemapColliderState::new(
        map.revision(),
        handle.id(),
        original,
        map.cell_bounds(),
        map.projection(),
        100.0,
    );

    assert!(handle.reload_with(Tileset {
        atlas: Handle::<TextureAtlas>::new(AssetId::new()),
        tile_size: UVec2::splat(16),
        tiles: vec![TileDef::from_rect(Rect2::new(
            Vec2::ZERO,
            Vec2::splat(16.0),
        ))],
    }));
    let reloaded = handle.get().unwrap();

    assert!(!state.dependencies_match(&map, &reloaded, 100.0));
}

#[test]
fn moving_the_bounds_makes_the_state_stale() {
    let handle = loaded_tileset(Some(TileCollision::Full));
    let mut map = tilemap(handle.clone());
    let loaded = handle.get().unwrap();
    let state = TilemapColliderState::new(
        map.revision(),
        handle.id(),
        loaded.clone(),
        map.cell_bounds(),
        map.projection(),
        100.0,
    );

    // Same size, one cell to the left.
    map.resize_bounds(RectInt::new(IVec2::new(-1, 0), IVec2::ONE))
        .unwrap();

    assert!(!state.dependencies_match(&map, &loaded, 100.0));
}
