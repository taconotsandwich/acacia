use acacia_navigation::NavigationWorld;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::FfiVec3;

use super::FfiNavMeshStats;

/// Copy the loaded navmesh agent type ids into the caller's buffer.
///
/// Returns the number of ids written when the buffer was large enough,
/// or `-(total)` (a negative count) when truncated, so the caller can
/// grow and retry. Returns `0` when no navmesh is loaded.
///
/// # Safety
///
/// `out_ids` must point to a writable region of at least `out_capacity`
/// `u32` elements, or be null when `out_capacity == 0`.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_debug_loaded_agent_types(
    out_ids: *mut u32,
    out_capacity: u32,
) -> i32 {
    let ids = match with_world(|world| {
        world
            .get_resource::<NavigationWorld>()
            .map(|nav| nav.loaded_agent_types())
    }) {
        Some(Some(ids)) => ids,
        Some(None) => {
            set_last_error("NavigationWorld resource not found");
            return -3;
        }
        None => {
            set_last_error("no world pointer set");
            return -3;
        }
    };
    let total = ids.len() as u32;
    if out_capacity < total {
        return -(total as i32);
    }
    if !out_ids.is_null() {
        for (i, id) in ids.iter().enumerate() {
            unsafe { *out_ids.add(i) = *id };
        }
    }
    total as i32
}

/// Read the navmesh statistics for the navmesh loaded for `agent_type_id`.
///
/// Returns `1` and fills `*out_stats` when the agent type has a loaded
/// navmesh, `0` otherwise.
///
/// # Safety
///
/// `out_stats` must be writable for `sizeof(FfiNavMeshStats)` bytes, or
/// null (in which case `0` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_debug_get_stats(
    agent_type_id: u32,
    out_stats: *mut FfiNavMeshStats,
) -> u8 {
    if out_stats.is_null() {
        return 0;
    }
    let stats = match with_world(|world| {
        world
            .get_resource::<NavigationWorld>()
            .and_then(|nav| nav.navmesh_stats(agent_type_id))
    }) {
        Some(Some(stats)) => stats,
        Some(None) => return 0,
        None => {
            set_last_error("no world pointer set");
            return 255;
        }
    };
    unsafe {
        *out_stats = FfiNavMeshStats {
            estimated_bytes: stats.estimated_bytes,
            vertex_count: stats.vertex_count,
            polygon_count: stats.polygon_count,
            off_mesh_link_count: stats.off_mesh_link_count,
            _padding: 0,
            bounds_min: FfiVec3 {
                x: stats.bounds_min.x,
                y: stats.bounds_min.y,
                z: stats.bounds_min.z,
            },
            bounds_max: FfiVec3 {
                x: stats.bounds_max.x,
                y: stats.bounds_max.y,
                z: stats.bounds_max.z,
            },
        };
    }
    1
}
