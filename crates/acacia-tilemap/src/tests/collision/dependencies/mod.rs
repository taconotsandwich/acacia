use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::{AssetId, Rect, RectInt, Vector2, Vector2Int};
use acacia_loader::Handle;
use acacia_render2d::TextureAtlas;
use glam::UVec2;

use crate::tile_data::{TileCell2D, TileData2D};
use crate::tileset::{TileCollision2D, TileDef2D};

use super::*;

fn loaded_tileset(collision: Option<TileCollision2D>) -> Handle<Tileset2D> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        crate::engine::tilemap2d::new_tileset_2d(
            Handle::<TextureAtlas>::new(AssetId::new()),
            UVec2::splat(16),
            vec![TileDef2D {
                sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
                anchor: None,
                collision,
                navigation: None,
                occluder: None,
                properties: Default::default(),
                animation: Vec::new(),
                auto_tile: None,
                scene: None,
                draw: true,
            }],
        ),
    );
    handle
}

fn tilemap(tileset: Handle<Tileset2D>) -> Tilemap2D {
    Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
                vec![TileCell2D::new(0)],
            )
            .unwrap(),
        )
}

#[test]
fn current_state_matches_without_scanning_tiles() {
    let handle = loaded_tileset(Some(TileCollision2D::Full));
    let map = tilemap(handle.clone());
    let loaded = handle.get().unwrap();
    let state = TilemapColliderState::new(&map, loaded.clone(), 100.0);

    assert!(state.is_current(&map, &loaded, 100.0));
    assert!(!state.is_current(&map, &loaded, 64.0));
}

#[test]
fn tileset_reload_changes_asset_generation_identity() {
    let handle = loaded_tileset(Some(TileCollision2D::Full));
    let map = tilemap(handle.clone());
    let original = handle.get().unwrap();
    let state = TilemapColliderState::new(&map, original, 100.0);

    assert!(acacia_loader::engine::handle_reload_with(
        &handle,
        crate::engine::tilemap2d::new_tileset_2d(
            Handle::<TextureAtlas>::new(AssetId::new()),
            UVec2::splat(16),
            vec![TileDef2D::from_rect(Rect::from_min_max(
                Vector2::ZERO,
                Vector2::splat(16.0),
            ))],
        )
    ));
    let reloaded = handle.get().unwrap();

    assert!(!state.dependencies_match(&map, &reloaded, 100.0));
}

#[test]
fn moving_the_bounds_makes_the_state_stale() {
    let handle = loaded_tileset(Some(TileCollision2D::Full));
    let mut map = tilemap(handle.clone());
    let loaded = handle.get().unwrap();
    let state = TilemapColliderState::new(&map, loaded.clone(), 100.0);

    // Same size, one cell to the left.
    map.resize_bounds(RectInt::new(Vector2Int::new(-1, 0), Vector2Int::ONE))
        .unwrap();

    assert!(!state.dependencies_match(&map, &loaded, 100.0));
}

#[test]
fn changing_the_grid_makes_the_state_stale() {
    let handle = loaded_tileset(Some(TileCollision2D::Full));
    let loaded = handle.get().unwrap();
    let mut map = tilemap(handle.clone());
    let square = TilemapColliderState::new(&map, loaded.clone(), 100.0);
    map.set_projection(crate::TilemapProjection::Hexagonal);
    assert!(!square.dependencies_match(&map, &loaded, 100.0));

    let hexagonal = TilemapColliderState::new(&map, loaded.clone(), 100.0);
    map.set_hex_side_length(4);
    assert!(!hexagonal.dependencies_match(&map, &loaded, 100.0));

    let sided = TilemapColliderState::new(&map, loaded.clone(), 100.0);
    map.set_stagger_axis(acacia_tilemap_core::TilemapStaggerAxis::X);
    assert!(!sided.dependencies_match(&map, &loaded, 100.0));
    assert!(TilemapColliderState::new(&map, loaded.clone(), 100.0).dependencies_match(&map, &loaded, 100.0));
}
