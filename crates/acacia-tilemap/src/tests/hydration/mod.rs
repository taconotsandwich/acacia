use super::*;
use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::{AssetId, RectInt, Vector2Int};
use acacia_ecs::World;
use acacia_loader::Handle;

use crate::{tile_data::TileCell2D, tileset::Tileset2D};

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectInt {
    RectInt::new(Vector2Int::new(x, y), Vector2Int::new(w, h))
}

fn tile_data(bounds: RectInt, tiles: Vec<TileCell2D>) -> TileData2D {
    TileData2D::new(bounds, tiles).expect("cells fill the bounds")
}

fn make_loaded_tile_data_handle(bounds: RectInt, tiles: Vec<TileCell2D>) -> Handle<TileData2D> {
    let handle = Handle::<TileData2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, tile_data(bounds, tiles));
    handle
}

/// A tilemap as a node file loads it: no bounds until hydration.
fn unhydrated_tilemap(tile_data: Handle<TileData2D>) -> Tilemap2D {
    Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
        .with_tile_data_handle(tile_data)
}

fn register_components(world: &mut World) {
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<TilemapHydrationState>("TilemapHydrationState");
}

#[test]
fn hydration_applies_the_bounds_and_cells_of_the_tile_data() {
    let mut world = World::new();
    register_components(&mut world);
    let tiles: Vec<TileCell2D> = (0..4).map(TileCell2D::new).collect();
    let handle = make_loaded_tile_data_handle(rect(-1, 2, 2, 2), tiles.clone());
    let entity = world.spawn();
    world.add_component(entity, unhydrated_tilemap(handle));

    hydrate_tilemap_2d_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.cell_bounds(), rect(-1, 2, 2, 2));
    assert_eq!(m.tiles(), tiles);
    assert_eq!(m.get_tile(Vector2Int::new(0, 3)), TileCell2D::new(3));
    assert!(world.get_component::<TilemapHydrationState>(entity).is_some());
}

#[test]
fn hydration_replaces_placeholder_bounds() {
    let mut world = World::new();
    register_components(&mut world);
    let handle = make_loaded_tile_data_handle(rect(0, 0, 3, 1), vec![TileCell2D::new(0); 3]);
    let entity = world.spawn();
    world.add_component(
        entity,
        Tilemap2D::default()
            .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
            .with_tile_data_handle(handle)
            .with_cell_bounds(rect(0, 0, 2, 2))
            .unwrap(),
    );

    hydrate_tilemap_2d_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.cell_bounds(), rect(0, 0, 3, 1));
    assert_eq!(m.tiles(), vec![TileCell2D::new(0); 3]);
}

#[test]
fn no_op_when_tile_data_handle_is_unloaded() {
    let mut world = World::new();
    register_components(&mut world);
    // Handle with no loaded payload.
    let handle = Handle::<TileData2D>::new(AssetId::new());
    let entity = world.spawn();
    world.add_component(entity, unhydrated_tilemap(handle));

    hydrate_tilemap_2d_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert!(m.is_empty());
    assert!(world.get_component::<TilemapHydrationState>(entity).is_none());
}

#[test]
fn a_tilemap_without_tile_data_keeps_its_cells() {
    let mut world = World::new();
    register_components(&mut world);
    let mut built = unhydrated_tilemap(Handle::<TileData2D>::new(AssetId::NIL));
    built.set_tile(Vector2Int::new(4, 4), TileCell2D::new(2)).unwrap();
    let entity = world.spawn();
    world.add_component(entity, built);

    hydrate_tilemap_2d_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.cell_bounds(), rect(4, 4, 1, 1));
    assert_eq!(m.get_tile(Vector2Int::new(4, 4)), TileCell2D::new(2));
}

#[test]
fn second_run_is_idempotent_after_initial_hydration() {
    let mut world = World::new();
    register_components(&mut world);
    let tiles: Vec<TileCell2D> = (0..4).map(TileCell2D::new).collect();
    let handle = make_loaded_tile_data_handle(rect(0, 0, 2, 2), tiles.clone());
    let entity = world.spawn();
    world.add_component(entity, unhydrated_tilemap(handle));

    hydrate_tilemap_2d_tiles_system(&mut world);
    hydrate_tilemap_2d_tiles_system(&mut world);
    hydrate_tilemap_2d_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.tiles(), tiles);
}

#[test]
fn hydrated_marker_keeps_later_edits_and_growth() {
    let mut world = World::new();
    register_components(&mut world);
    let handle = make_loaded_tile_data_handle(rect(0, 0, 2, 2), (0..4).map(TileCell2D::new).collect());
    let entity = world.spawn();
    world.add_component(entity, unhydrated_tilemap(handle));

    hydrate_tilemap_2d_tiles_system(&mut world);
    let mut edited = world.get_component::<Tilemap2D>(entity).unwrap().clone();
    edited.set_tile(Vector2Int::new(0, 0), TileCell2D::EMPTY).unwrap();
    edited.set_tile(Vector2Int::new(3, 0), TileCell2D::new(9)).unwrap();
    world.add_component(entity, edited);

    hydrate_tilemap_2d_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.cell_bounds(), rect(0, 0, 4, 2));
    assert_eq!(m.get_tile(Vector2Int::new(0, 0)), TileCell2D::EMPTY);
    assert_eq!(m.get_tile(Vector2Int::new(3, 0)), TileCell2D::new(9));
}

#[test]
fn hydration_marker_invalidates_when_tile_data_handle_changes() {
    let mut world = World::new();
    register_components(&mut world);
    let first = make_loaded_tile_data_handle(rect(0, 0, 2, 2), (0..4).map(TileCell2D::new).collect());
    let second_tiles: Vec<TileCell2D> = (4..8).map(TileCell2D::new).collect();
    let second = make_loaded_tile_data_handle(rect(5, 5, 4, 1), second_tiles.clone());
    let entity = world.spawn();
    world.add_component(entity, unhydrated_tilemap(first));
    hydrate_tilemap_2d_tiles_system(&mut world);

    let mut changed = world.get_component::<Tilemap2D>(entity).unwrap().clone();
    changed.set_tile_data_handle(second.clone());
    world.add_component(entity, changed);

    hydrate_tilemap_2d_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.cell_bounds(), rect(5, 5, 4, 1));
    assert_eq!(m.tiles(), second_tiles);
    let state = world.get_component::<TilemapHydrationState>(entity).unwrap();
    assert_eq!(state.tile_data, second.id());
}

#[test]
fn matches_tile_data_requires_matching_bounds_and_tiles() {
    use crate::hydration::HydratableTilemap;

    let tiles = (0..4).map(TileCell2D::new).collect::<Vec<_>>();
    let data = tile_data(rect(0, 0, 2, 2), tiles.clone());
    let matching = Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(TileData2D::new(rect(0, 0, 2, 2), tiles).unwrap());
    assert!(matching.matches_tile_data(&data));

    let different_tiles = Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                rect(0, 0, 2, 2),
                vec![
                    TileCell2D::new(9),
                    TileCell2D::new(1),
                    TileCell2D::new(2),
                    TileCell2D::new(3),
                ],
            )
            .unwrap(),
        );
    assert!(!different_tiles.matches_tile_data(&data));
}
