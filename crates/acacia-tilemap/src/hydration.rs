//! Tile-data hydration system.
//!
//! A `Tilemap2D` deserialised from a node file starts with empty
//! [`cell_bounds`](crate::Tilemap2D::cell_bounds); the real bounds and
//! cells live in the separate [`TileData`] binary asset referenced by
//! [`tile_data`](crate::Tilemap2D::tile_data). This module's system polls
//! every frame, checks whether the asset is loaded, and applies the decoded
//! bounds and cells to the component once it's ready.
//!
//! The system is idempotent: once a tilemap has applied the `TileData` it
//! references, the system is a no-op for it until the handle changes.

use acacia_core::{AssetId, ComponentTypeId};
use acacia_ecs::Component;
use acacia_ecs::world::World;
use acacia_loader::{AssetServer, Handle};

use crate::tile_data::TileData;
use crate::tilemap::Tilemap2D;

/// The tile-data asset last applied to a tilemap. Hydration skips the
/// tilemap while it still references that asset, so later runtime edits
/// stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
pub struct TilemapHydrationState {
    pub tile_data: AssetId,
}

/// `PreRender` system: for every entity with a [`Tilemap2D`] that references
/// a [`TileData`] asset it has not applied yet, copy the asset's bounds and
/// cells into the component. Skips entities with no tile-data asset or whose
/// asset is missing or still loading.
pub fn hydrate_tilemap_tiles_system(world: &mut World) {
    let tilemap_tid = ComponentTypeId::of::<Tilemap2D>();
    let hydration_tid = ComponentTypeId::of::<TilemapHydrationState>();

    let mut candidates: Vec<(acacia_core::Entity, Handle<TileData>)> = Vec::new();
    for table in world.archetypes().tables() {
        if !table.has_component(tilemap_tid) {
            continue;
        }
        for (_, entity) in table.rows() {
            if let Some(tilemap) = world.get_component::<Tilemap2D>(entity) {
                let tile_data = tilemap.tile_data().id();
                if tile_data == AssetId::NIL {
                    continue;
                }
                if table.has_component(hydration_tid)
                    && world
                        .get_component::<TilemapHydrationState>(entity)
                        .is_some_and(|state| state.tile_data == tile_data)
                {
                    continue;
                }
                candidates.push((entity, tilemap.tile_data().clone()));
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
        };
        if tiles_already_match(&tilemap_ref, &loaded) {
            drop(tilemap_ref);
            world.add_component(entity, marker);
            continue;
        }
        // Clone the component, drop the read borrow, then mutate it via a
        // clone-and-replace round-trip (matches the pattern used by
        // `sync_camera2d_projection_system`).
        let mut updated = tilemap_ref.clone();
        drop(tilemap_ref);
        updated.apply_tile_data(&loaded);
        world.add_component(entity, updated);
        world.add_component(entity, marker);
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
    tilemap.cell_bounds() == loaded.cell_bounds() && tilemap.tiles() == loaded.tiles()
}

#[cfg(test)]
#[path = "tests/hydration/mod.rs"]
mod tests;
