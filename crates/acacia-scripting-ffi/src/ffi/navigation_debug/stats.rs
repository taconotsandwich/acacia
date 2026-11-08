use acacia_navigation_core::NavigationWorld;
use acacia_scripting_core::abi::{Out, copy_truncating, query_out_slice, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{FfiVec3, report};

use super::FfiNavMeshStats;

/// Copy the loaded navmesh agent type ids into the caller's buffer.
///
/// Returns the number of ids written when the buffer was large enough,
/// or `-(total)` (a negative count) when truncated, so the caller can
/// grow and retry. Returns `0` when no navmesh is loaded.
///
/// # Safety
///
/// `out_ids` points to `out_capacity` writable `u32` slots, or is null to ask
/// only for the count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_debug_loaded_agent_types(
    out_ids: *mut u32,
    out_capacity: u32,
) -> i32 {
    // SAFETY: C# passes `out_ids` as `out_capacity` writable ids, or null.
    let out_ids = match unsafe { query_out_slice(out_ids, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_ids", err);
            return -2;
        }
    };
    let ids = match read_resource_optional::<NavigationWorld, _>(|nav| nav.loaded_agent_types()) {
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
    if ids.len() > out_capacity as usize {
        return -(ids.len() as i32);
    }
    copy_truncating(out_ids, &ids).required as i32
}

/// Read the navmesh statistics for the navmesh loaded for `agent_type_id`.
///
/// Returns `1` and fills `*out_stats` when the agent type has a loaded
/// navmesh, `0` otherwise.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_debug_get_stats(
    agent_type_id: u32,
    out_stats: Out<'_, FfiNavMeshStats>,
) -> u8 {
    let out_stats = match required(out_stats) {
        Ok(out) => out,
        Err(err) => {
            report("out_stats", err);
            return 0;
        }
    };
    let stats = match read_resource_optional::<NavigationWorld, _>(|nav| {
        nav.navmesh_stats(agent_type_id)
    }) {
        Some(Some(Some(stats))) => stats,
        Some(Some(None)) | Some(None) => return 0,
        None => {
            set_last_error("no world pointer set");
            return 255;
        }
    };
    out_stats.write(FfiNavMeshStats {
        estimated_bytes: stats.estimated_bytes,
        vertex_count: stats.vertex_count,
        polygon_count: stats.polygon_count,
        off_mesh_link_count: stats.off_mesh_link_count,
        _padding: 0,
        bounds_min: FfiVec3::from(stats.bounds_min),
        bounds_max: FfiVec3::from(stats.bounds_max),
    });
    1
}
