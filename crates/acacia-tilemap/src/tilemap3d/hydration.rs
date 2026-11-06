//! Copy each `Tilemap3D`'s [`TileData3D`] asset into the component once it
//! loads.
//!
//! A `Tilemap3D` read from a node file starts with no cells; they live in
//! the asset its [`tile_data`](Tilemap3D::tile_data) handle names. Once a
//! tilemap applied that asset, hydration leaves it alone until the handle
//! names another, so runtime edits stay.

use acacia_core::{Asset, AssetId, ComponentTypeId, Entity};
use acacia_ecs::Component;
use acacia_ecs::world::World;
use acacia_loader::{AssetServer, Handle};

use super::cells::TileData3D;
use super::tilemap::Tilemap3D;

/// The tile-data asset last applied to a tilemap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
pub struct Tilemap3DHydrationState {
    pub tile_data: AssetId,
}

/// `PreRender` system: apply the loaded [`TileData3D`] of every
/// [`Tilemap3D`] that has not applied it yet. Tilemaps with no tile data, or
/// whose asset is missing or still loading, are skipped.
pub fn hydrate_tilemap3d_cells_system(world: &mut World) {
    let tilemap_tid = ComponentTypeId::of::<Tilemap3D>();
    let hydration_tid = ComponentTypeId::of::<Tilemap3DHydrationState>();

    let mut candidates: Vec<(Entity, Handle<TileData3D>)> = Vec::new();
    for table in world.archetypes().tables() {
        if !table.has_component(tilemap_tid) {
            continue;
        }
        for (_, entity) in table.rows() {
            let Some(tilemap) = world.get_component::<Tilemap3D>(entity) else {
                continue;
            };
            let tile_data = tilemap.tile_data().id();
            if tile_data == AssetId::NIL {
                continue;
            }
            if table.has_component(hydration_tid)
                && world
                    .get_component::<Tilemap3DHydrationState>(entity)
                    .is_some_and(|state| state.tile_data == tile_data)
            {
                continue;
            }
            candidates.push((entity, tilemap.tile_data().clone()));
        }
    }

    for (entity, handle) in candidates {
        let server = world.get_resource::<AssetServer>();
        let handle = canonical_handle(server.as_deref(), &handle);
        drop(server);
        let Some(loaded) = handle.get() else {
            continue;
        };
        let Some(tilemap) = world.get_component::<Tilemap3D>(entity) else {
            continue;
        };
        let marker = Tilemap3DHydrationState {
            tile_data: handle.id(),
        };
        if tilemap.cells() == &*loaded {
            drop(tilemap);
            world.add_component(entity, marker);
            continue;
        }
        let mut updated = tilemap.clone();
        drop(tilemap);
        updated.apply_tile_data(&loaded);
        world.add_component(entity, updated);
        world.add_component(entity, marker);
    }
}

/// A handle that already holds its data (set up by a test or baked in) is
/// used as is; a bare one resolves through the server's canonical table.
fn canonical_handle<T: Asset>(server: Option<&AssetServer>, handle: &Handle<T>) -> Handle<T> {
    if handle.get().is_some() {
        return handle.clone();
    }
    match server {
        Some(server) => server
            .get_handle::<T>(handle.id())
            .unwrap_or_else(|| server.load::<T>(handle.id())),
        None => handle.clone(),
    }
}
