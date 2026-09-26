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
use acacia_ecs::{Component, IncludeInactive};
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
    for table in world.archetypes().tables(IncludeInactive) {
        if !table.has_component(tilemap_tid) {
            continue;
        }
        for (_, entity) in table.rows(IncludeInactive) {
            if let Some(tilemap) = world.get_component::<Tilemap2D>(entity) {
                if tilemap.is_empty() {
                    continue;
                }
                if table.has_component(hydration_tid)
                    && world
                        .get_component::<TilemapHydrationState>(entity)
                        .is_some_and(|state| {
                            state.tile_data == tilemap.tile_data().id()
                                && state.size == tilemap.size()
                                && state.cell_count == tilemap.tiles().len()
                        })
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
#[path = "tests/hydration/mod.rs"]
mod tests;
