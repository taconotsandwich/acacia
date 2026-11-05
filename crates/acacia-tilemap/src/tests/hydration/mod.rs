use super::*;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::IVec2;

use crate::rect_int::RectInt;
use crate::{tile_data::TileCell, tileset::Tileset};

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectInt {
    RectInt::new(IVec2::new(x, y), IVec2::new(w, h))
}

fn tile_data(bounds: RectInt, tiles: Vec<TileCell>) -> TileData {
    TileData::new(bounds, tiles).expect("cells fill the bounds")
}

fn make_loaded_tile_data_handle(bounds: RectInt, tiles: Vec<TileCell>) -> Handle<TileData> {
    let handle = Handle::<TileData>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(tile_data(bounds, tiles));
    handle
}

/// A tilemap as a node file loads it: no bounds until hydration.
fn unhydrated_tilemap(tile_data: Handle<TileData>) -> Tilemap2D {
    Tilemap2D::empty(
        Handle::<Tileset>::new(AssetId::new()),
        tile_data,
        RectInt::default(),
        0,
        0,
    )
}

fn register_components(world: &mut World) {
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<TilemapHydrationState>("TilemapHydrationState");
}

struct TestTileDataLoader;

impl AssetLoader for TestTileDataLoader {
    type Asset = TileData;

    fn load(
        &self,
        _bytes: &[u8],
        _ctx: &mut LoadContext,
    ) -> Result<TileData, acacia_loader::AssetError> {
        Ok(tile_data(
            rect(0, 0, 2, 2),
            (0..4).map(TileCell::new).collect(),
        ))
    }

    fn extensions(&self) -> &[&str] {
        &["test-tiledata"]
    }
}

#[test]
fn canonical_tile_data_handle_resolves_bare_handle_from_asset_server() {
    let id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(TestTileDataLoader);
    let loaded = server.load_from_bytes::<TileData>(id, b"tiles");
    assert!(loaded.get().is_some());

    let bare = Handle::<TileData>::new(id);
    assert!(bare.get().is_none());

    let resolved = canonical_tile_data_handle(Some(&server), &bare);
    assert_eq!(resolved.id(), id);
    assert!(resolved.get().is_some());
}

#[test]
fn hydration_applies_the_bounds_and_cells_of_the_tile_data() {
    let mut world = World::new();
    register_components(&mut world);
    let tiles: Vec<TileCell> = (0..4).map(TileCell::new).collect();
    let handle = make_loaded_tile_data_handle(rect(-1, 2, 2, 2), tiles.clone());
    let entity = world.spawn();
    world.add_component(entity, unhydrated_tilemap(handle));

    hydrate_tilemap_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.cell_bounds(), rect(-1, 2, 2, 2));
    assert_eq!(m.tiles(), tiles);
    assert_eq!(m.get_tile(IVec2::new(0, 3)), TileCell::new(3));
    assert!(
        world
            .get_component::<TilemapHydrationState>(entity)
            .is_some()
    );
}

#[test]
fn hydration_replaces_placeholder_bounds() {
    let mut world = World::new();
    register_components(&mut world);
    let handle = make_loaded_tile_data_handle(rect(0, 0, 3, 1), vec![TileCell::new(0); 3]);
    let entity = world.spawn();
    world.add_component(
        entity,
        Tilemap2D::empty(
            Handle::<Tileset>::new(AssetId::new()),
            handle,
            rect(0, 0, 2, 2),
            0,
            0,
        ),
    );

    hydrate_tilemap_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.cell_bounds(), rect(0, 0, 3, 1));
    assert_eq!(m.tiles(), vec![TileCell::new(0); 3]);
}

#[test]
fn no_op_when_tile_data_handle_is_unloaded() {
    let mut world = World::new();
    register_components(&mut world);
    // Handle with no loaded payload.
    let handle = Handle::<TileData>::new(AssetId::new());
    let entity = world.spawn();
    world.add_component(entity, unhydrated_tilemap(handle));

    hydrate_tilemap_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert!(m.is_empty());
    assert!(
        world
            .get_component::<TilemapHydrationState>(entity)
            .is_none()
    );
}

#[test]
fn a_tilemap_without_tile_data_keeps_its_cells() {
    let mut world = World::new();
    register_components(&mut world);
    let mut built = unhydrated_tilemap(Handle::<TileData>::new(AssetId::NIL));
    built.set_tile(IVec2::new(4, 4), TileCell::new(2)).unwrap();
    let entity = world.spawn();
    world.add_component(entity, built);

    hydrate_tilemap_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.cell_bounds(), rect(4, 4, 1, 1));
    assert_eq!(m.get_tile(IVec2::new(4, 4)), TileCell::new(2));
}

#[test]
fn second_run_is_idempotent_after_initial_hydration() {
    let mut world = World::new();
    register_components(&mut world);
    let tiles: Vec<TileCell> = (0..4).map(TileCell::new).collect();
    let handle = make_loaded_tile_data_handle(rect(0, 0, 2, 2), tiles.clone());
    let entity = world.spawn();
    world.add_component(entity, unhydrated_tilemap(handle));

    hydrate_tilemap_tiles_system(&mut world);
    hydrate_tilemap_tiles_system(&mut world);
    hydrate_tilemap_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.tiles(), tiles);
}

#[test]
fn hydrated_marker_keeps_later_edits_and_growth() {
    let mut world = World::new();
    register_components(&mut world);
    let handle =
        make_loaded_tile_data_handle(rect(0, 0, 2, 2), (0..4).map(TileCell::new).collect());
    let entity = world.spawn();
    world.add_component(entity, unhydrated_tilemap(handle));

    hydrate_tilemap_tiles_system(&mut world);
    let mut edited = world.get_component::<Tilemap2D>(entity).unwrap().clone();
    edited.set_tile(IVec2::new(0, 0), TileCell::EMPTY).unwrap();
    edited.set_tile(IVec2::new(3, 0), TileCell::new(9)).unwrap();
    world.add_component(entity, edited);

    hydrate_tilemap_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.cell_bounds(), rect(0, 0, 4, 2));
    assert_eq!(m.get_tile(IVec2::new(0, 0)), TileCell::EMPTY);
    assert_eq!(m.get_tile(IVec2::new(3, 0)), TileCell::new(9));
}

#[test]
fn hydration_marker_invalidates_when_tile_data_handle_changes() {
    let mut world = World::new();
    register_components(&mut world);
    let first = make_loaded_tile_data_handle(rect(0, 0, 2, 2), (0..4).map(TileCell::new).collect());
    let second_tiles: Vec<TileCell> = (4..8).map(TileCell::new).collect();
    let second = make_loaded_tile_data_handle(rect(5, 5, 4, 1), second_tiles.clone());
    let entity = world.spawn();
    world.add_component(entity, unhydrated_tilemap(first));
    hydrate_tilemap_tiles_system(&mut world);

    let mut changed = world.get_component::<Tilemap2D>(entity).unwrap().clone();
    changed.set_tile_data(second.clone());
    world.add_component(entity, changed);

    hydrate_tilemap_tiles_system(&mut world);

    let m = world.get_component::<Tilemap2D>(entity).unwrap();
    assert_eq!(m.cell_bounds(), rect(5, 5, 4, 1));
    assert_eq!(m.tiles(), second_tiles);
    let state = world
        .get_component::<TilemapHydrationState>(entity)
        .unwrap();
    assert_eq!(state.tile_data, second.id());
}
