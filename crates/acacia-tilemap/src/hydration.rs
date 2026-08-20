//! Tile-data hydration system.
//!
//! The `Tilemap2D` component's [`tiles`](crate::Tilemap2D::tiles) field starts
//! empty (or as an all-empty placeholder of the expected length) after the
//! node-file descriptor deserialises it; the real tile grid lives in the
//! separate [`TileData`] binary asset referenced by
//! [`tile_data`](crate::Tilemap2D::tile_data). This module's system polls every
//! frame, checks whether the asset is loaded, and applies the decoded grid
//! to the component once it's ready.
//!
//! The system is idempotent: once `Tilemap2D.tiles` matches the loaded
//! `TileData`, the system is a no-op until either the handle changes or the
//! asset is reloaded.

use acacia_core::{AssetId, ComponentTypeId};
use acacia_ecs::world::World;
use acacia_ecs::Component;
use acacia_loader::{AssetServer, Handle};

use crate::tile_data::TileData;
use crate::tilemap::Tilemap2D;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
pub struct TilemapHydrationState {
    pub tile_data: AssetId,
    pub size: glam::UVec2,
    pub cell_count: usize,
}

/// `PreRender` system: for every entity with a [`Tilemap2D`] whose tile grid
/// is empty (or out of sync with the latest loaded [`TileData`]), copy the
/// asset's tile array into the component. Skips entities whose tile-data
/// asset is missing, still loading, or whose payload length doesn't match
/// the tilemap's grid size.
pub fn hydrate_tilemap_tiles_system(world: &mut World) {
    let tilemap_tid = ComponentTypeId::of::<Tilemap2D>();
    let hydration_tid = ComponentTypeId::of::<TilemapHydrationState>();

    let mut candidates: Vec<(acacia_core::Entity, Handle<TileData>)> = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(tilemap_tid) {
            continue;
        }
        for entity in table.entities() {
            if let Some(tilemap) = world.get_component::<Tilemap2D>(*entity) {
                if tilemap.is_empty() {
                    continue;
                }
                if table.has_component(hydration_tid)
                    && world
                        .get_component::<TilemapHydrationState>(*entity)
                        .is_some_and(|state| {
                            state.tile_data == tilemap.tile_data().id()
                                && state.size == tilemap.size()
                                && state.cell_count == tilemap.tiles().len()
                        })
                {
                    continue;
                }
                candidates.push((*entity, tilemap.tile_data().clone()));
            }
        }
    }

    for (entity, tile_data_handle) in candidates {
        let server = world.get_resource::<AssetServer>();
        let tile_data_handle = canonical_tile_data_handle(server.as_deref(), &tile_data_handle);
        drop(server);
        let Some(loaded) = tile_data_handle.get() else {
            continue;
        };
        let Some(tilemap_ref) = world.get_component::<Tilemap2D>(entity) else {
            continue;
        };
        let marker = TilemapHydrationState {
            tile_data: tile_data_handle.id(),
            size: tilemap_ref.size(),
            cell_count: loaded.tiles.len(),
        };
        if tiles_already_match(&tilemap_ref, &loaded) {
            drop(tilemap_ref);
            world.add_component(entity, marker);
            continue;
        }
        // Clone the asset's tile array off the Arc, drop the read borrow,
        // then mutate the component via a clone-and-replace round-trip
        // (matches the pattern used by `sync_camera2d_projection_system`).
        let new_tiles = loaded.tiles.clone();
        let mut updated = tilemap_ref.clone();
        drop(tilemap_ref);
        if updated
            .apply_tile_data(&TileData { tiles: new_tiles })
            .is_ok()
        {
            world.add_component(entity, updated);
            world.add_component(entity, marker);
        }
    }
}

fn canonical_tile_data_handle(
    server: Option<&AssetServer>,
    handle: &Handle<TileData>,
) -> Handle<TileData> {
    // A handle that already carries loaded data (baked into a node file, or set
    // up directly in tests) is authoritative — use it as-is. Only a bare runtime
    // handle, whose payload lives in the server's canonical table, needs to be
    // resolved through the AssetServer. Mirrors the atlas resolver in frame_prep.
    if handle.get().is_some() {
        return handle.clone();
    }
    match server {
        Some(server) => server
            .get_handle::<TileData>(handle.id())
            .unwrap_or_else(|| server.load::<TileData>(handle.id())),
        None => handle.clone(),
    }
}

fn tiles_already_match(tilemap: &Tilemap2D, loaded: &TileData) -> bool {
    tilemap.tiles().len() == loaded.tiles.len() && tilemap.tiles() == loaded.tiles
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_ecs::World;
    use acacia_loader::loader::{AssetLoader, LoadContext};
    use acacia_loader::Handle;
    use glam::UVec2;

    use crate::{tile_data::TileCell, tileset::Tileset};

    fn make_loaded_tile_data_handle(tiles: Vec<TileCell>) -> Handle<TileData> {
        let handle = Handle::<TileData>::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(TileData { tiles });
        handle
    }

    fn empty_tilemap(tile_data: Handle<TileData>, size: UVec2) -> Tilemap2D {
        Tilemap2D::empty(
            Handle::<Tileset>::new(AssetId::new()),
            tile_data,
            size,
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
            Ok(TileData {
                tiles: (0..4).map(TileCell::new).collect(),
            })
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
    fn hydrates_tilemap_when_tile_data_is_loaded() {
        let mut world = World::new();
        register_components(&mut world);
        let tiles: Vec<TileCell> = (0..4).map(TileCell::new).collect();
        let handle = make_loaded_tile_data_handle(tiles.clone());
        let entity = world.spawn();
        world.add_component(entity, empty_tilemap(handle, UVec2::new(2, 2)));

        hydrate_tilemap_tiles_system(&mut world);

        let m = world.get_component::<Tilemap2D>(entity).unwrap();
        assert_eq!(m.tiles(), tiles);
        assert!(world
            .get_component::<TilemapHydrationState>(entity)
            .is_some());
    }

    #[test]
    fn no_op_when_tile_data_handle_is_unloaded() {
        let mut world = World::new();
        register_components(&mut world);
        // Handle with no loaded payload.
        let handle = Handle::<TileData>::new(AssetId::new());
        let entity = world.spawn();
        world.add_component(entity, empty_tilemap(handle, UVec2::new(2, 2)));

        hydrate_tilemap_tiles_system(&mut world);

        let m = world.get_component::<Tilemap2D>(entity).unwrap();
        assert!(m.tiles().iter().all(|t| t.is_empty()));
    }

    #[test]
    fn skips_empty_tilemap_even_when_payload_is_present() {
        // Tilemap2D grid is size-zero, so `is_empty()` returns true and the
        // early-skip in `hydrate_tilemap_tiles_system` must fire. To prove
        // the skip is actually executed (rather than the system "happening
        // to do nothing" because both sides are zero-length), give the
        // handle a non-empty payload. A non-skip code path would either
        // panic in `apply_tile_data` (length mismatch: tiles.len() == 0,
        // data.len() == 4) or silently corrupt the grid; either way the
        // post-hydration `tiles.is_empty()` would be false. With the skip,
        // tiles stays empty.
        let mut world = World::new();
        register_components(&mut world);
        let handle = make_loaded_tile_data_handle(vec![TileCell::new(0); 4]);
        let entity = world.spawn();
        world.add_component(entity, empty_tilemap(handle, UVec2::ZERO));

        hydrate_tilemap_tiles_system(&mut world);

        let m = world.get_component::<Tilemap2D>(entity).unwrap();
        assert!(m.tiles().is_empty());
    }

    #[test]
    fn skips_hydration_on_length_mismatch() {
        let mut world = World::new();
        register_components(&mut world);
        // Tile data has 6 cells but the tilemap is 2x2 (4 cells).
        let handle = make_loaded_tile_data_handle(vec![TileCell::new(0); 6]);
        let entity = world.spawn();
        world.add_component(entity, empty_tilemap(handle, UVec2::new(2, 2)));

        hydrate_tilemap_tiles_system(&mut world);

        let m = world.get_component::<Tilemap2D>(entity).unwrap();
        assert!(
            m.tiles().iter().all(|t| t.is_empty()),
            "length mismatch should leave the placeholder tiles untouched"
        );
    }

    #[test]
    fn second_run_is_idempotent_after_initial_hydration() {
        let mut world = World::new();
        register_components(&mut world);
        let tiles: Vec<TileCell> = (0..4).map(TileCell::new).collect();
        let handle = make_loaded_tile_data_handle(tiles.clone());
        let entity = world.spawn();
        world.add_component(entity, empty_tilemap(handle, UVec2::new(2, 2)));

        hydrate_tilemap_tiles_system(&mut world);
        hydrate_tilemap_tiles_system(&mut world);
        hydrate_tilemap_tiles_system(&mut world);

        let m = world.get_component::<Tilemap2D>(entity).unwrap();
        assert_eq!(m.tiles(), tiles);
    }

    #[test]
    fn hydrated_marker_skips_recomparison_on_later_frames() {
        let mut world = World::new();
        register_components(&mut world);
        let handle = make_loaded_tile_data_handle((0..4).map(TileCell::new).collect());
        let entity = world.spawn();
        world.add_component(entity, empty_tilemap(handle, UVec2::new(2, 2)));

        hydrate_tilemap_tiles_system(&mut world);
        let mut edited = world.get_component::<Tilemap2D>(entity).unwrap().clone();
        edited.set_tile(0, 0, TileCell::EMPTY).unwrap();
        world.add_component(entity, edited);

        hydrate_tilemap_tiles_system(&mut world);

        let m = world.get_component::<Tilemap2D>(entity).unwrap();
        assert_eq!(m.tiles()[0], TileCell::EMPTY);
    }

    #[test]
    fn hydration_marker_invalidates_when_tile_data_handle_changes() {
        let mut world = World::new();
        register_components(&mut world);
        let first = make_loaded_tile_data_handle((0..4).map(TileCell::new).collect());
        let second_tiles: Vec<TileCell> = (4..8).map(TileCell::new).collect();
        let second = make_loaded_tile_data_handle(second_tiles.clone());
        let entity = world.spawn();
        world.add_component(entity, empty_tilemap(first, UVec2::new(2, 2)));
        hydrate_tilemap_tiles_system(&mut world);

        let mut changed = world.get_component::<Tilemap2D>(entity).unwrap().clone();
        changed.set_tile_data(second.clone());
        changed
            .apply_tile_data(&TileData {
                tiles: vec![TileCell::EMPTY; 4],
            })
            .unwrap();
        world.add_component(entity, changed);

        hydrate_tilemap_tiles_system(&mut world);

        let m = world.get_component::<Tilemap2D>(entity).unwrap();
        assert_eq!(m.tiles(), second_tiles);
        let state = world
            .get_component::<TilemapHydrationState>(entity)
            .unwrap();
        assert_eq!(state.tile_data, second.id());
    }
}
