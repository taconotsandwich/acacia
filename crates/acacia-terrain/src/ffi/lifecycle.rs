use super::common::{coord_in_grid, find_tile_child, tile_state_to_u32};
use crate::{Terrain3D, TerrainGpuReleaseQueue, TerrainTile, TileState};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::UVec2;

/// Evict a script-created tile at `(x, y)`: drop its CPU data, queue its GPU
/// texture-array slot for release when rendering is present, and remove its
/// physics collider. This is the only exit for script-created tiles (streamed
/// tiles are managed by the camera-distance system). The tile transitions to
/// `Unloaded`; subsequent writes against it fail until it is re-created.
///
/// Returns [`StatusCode::Ok`] on success. Status codes: `EntityDead`,
/// `ComponentNotFound`, `InvalidArgument` (coord out of grid),
/// `InvalidHandle` (no script-created tile at the cell), `InternalError`.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain_release_tile(entity: FfiEntity, x: u32, y: u32) -> StatusCode {
    with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world
            .get_component::<Terrain3D>(e)
            .map(|terrain| terrain.clone())
        else {
            set_last_error("entity has no Terrain3D component");
            return StatusCode::ComponentNotFound;
        };
        let coord = UVec2::new(x, y);
        if !coord_in_grid(coord, terrain.grid_size) {
            set_last_error("terrain tile coordinate is outside the grid");
            return StatusCode::InvalidArgument;
        }
        let Some(child) = find_tile_child(world, e, coord) else {
            set_last_error("no tile at the requested coordinate");
            return StatusCode::InvalidHandle;
        };
        let Some(tile) = world
            .get_component::<TerrainTile>(child)
            .map(|tile| tile.clone())
        else {
            set_last_error("no tile at the requested coordinate");
            return StatusCode::InvalidHandle;
        };
        if !tile.scripted {
            set_last_error("acacia_terrain_release_tile only evicts script-created tiles");
            return StatusCode::InvalidHandle;
        }
        if let Some(queue) = world.get_resource_mut::<TerrainGpuReleaseQueue>() {
            queue.enqueue(e, coord);
        }
        let mut next = tile;
        next.state = TileState::Unloaded;
        next.tile_data = None;
        next.dirty_region = None;
        next.pending_collider_rebuild = false;
        next.pending_save = false;
        next.scripted = false;
        next.target_mip = 0;
        world.add_component(child, next);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Write the [`TileState`] of the tile at grid cell `(x, y)` into
/// `out_state` as a `u32`: `0 = Unloaded`, `1 = Loading`, `2 = Loaded`,
/// `3 = Active`. A cell with no spawned tile entity reports `Unloaded`.
///
/// Returns [`StatusCode::Ok`] on success. Status codes: `EntityDead`,
/// `ComponentNotFound`, `InvalidArgument` (coord out of grid or null
/// out pointer), `InternalError`.
///
/// # Safety
///
/// `out_state` must point to one writable `u32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain_get_tile_state(
    entity: FfiEntity,
    x: u32,
    y: u32,
    out_state: *mut u32,
) -> StatusCode {
    if out_state.is_null() {
        set_last_error("null out_state pointer");
        return StatusCode::InvalidArgument;
    }
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world
            .get_component::<Terrain3D>(e)
            .map(|terrain| terrain.clone())
        else {
            set_last_error("entity has no Terrain3D component");
            return StatusCode::ComponentNotFound;
        };
        let coord = UVec2::new(x, y);
        if !coord_in_grid(coord, terrain.grid_size) {
            set_last_error("terrain tile coordinate is outside the grid");
            return StatusCode::InvalidArgument;
        }
        let state = find_tile_child(world, e, coord)
            .and_then(|child| world.get_component::<TerrainTile>(child).map(|t| t.state))
            .unwrap_or(TileState::Unloaded);
        unsafe {
            *out_state = tile_state_to_u32(state);
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}
