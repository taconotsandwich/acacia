//! FFI bridge for 2D navigation runtime stats. Mirrors
//! `crates/acacia-bindgen/api/navigation_debug.toml`.

use acacia_ffi_abi::{ArgError, Out, copy_truncating, query_out_slice};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation2d::NavigationWorld2D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{FfiVec2, StatusCode, report};

/// FFI-safe mirror of [`acacia_navigation2d::NavMeshStats2D`]. Matches the
/// `NavMeshStats2DFfi` shape declared in
/// `crates/acacia-bindgen/api/navigation_debug.toml`; bindgen's layout
/// assertions verify the wire format against this Rust struct.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshStats2D {
    pub estimated_bytes: u64,
    pub vertex_count: u32,
    pub polygon_count: u32,
    pub bounds_min: FfiVec2,
    pub bounds_max: FfiVec2,
}

/// Copy the loaded 2D navmesh agent type ids into the caller's buffer.
///
/// Writes the total id count to `out_required` and copies as many ids as fit.
/// The caller grows its buffer and retries while `out_required` exceeds the
/// capacity it passed. A null `out_ids` asks only for the count.
///
/// # Safety
///
/// `out_ids` points to `out_capacity` writable `u32` slots, or is null to ask
/// only for the count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav2d_loaded_agent_types(
    out_ids: *mut u32,
    out_capacity: u32,
    out_required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_required.is_null() {
            return report("out_required", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_ids` as `out_capacity` writable ids, or null.
        let out_ids = match unsafe { query_out_slice(out_ids, out_capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_ids", err),
        };
        let mut out_required = out_required;
        out_required.reborrow().write(0);
        let ids = match read_resource_optional::<NavigationWorld2D, _>(|nav| {
            nav.loaded_agent_types()
                .into_iter()
                .map(|id| id.value())
                .collect::<Vec<u32>>()
        }) {
            Some(Some(ids)) => ids,
            Some(None) => {
                set_last_error("NavigationWorld2D resource not found");
                return StatusCode::InternalError;
            }
            None => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        };
        let Ok(total) = u32::try_from(copy_truncating(out_ids, &ids).required) else {
            set_last_error("loaded agent type count exceeds u32");
            return StatusCode::InternalError;
        };
        out_required.write(total);
        StatusCode::Ok
    })
}

/// Read the navmesh statistics for the 2D navmesh loaded for `agent_type_id`.
///
/// Returns `1` and fills `*out_stats` when the agent type has a loaded
/// navmesh, `0` otherwise.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_get_stats(agent_type_id: u32, out_stats: Out<'_, FfiNavMeshStats2D>) -> u8 {
    acacia_ffi_abi::guard(|| {
        let agent_type_id = NavAgentTypeId::new(agent_type_id);
        if out_stats.is_null() {
            report("out_stats", ArgError::Null { len: None });
            return 0;
        }
        let stats = match read_resource_optional::<NavigationWorld2D, _>(|nav| {
            acacia_navigation2d::engine::nav_mesh_stats(nav, agent_type_id)
        }) {
            Some(Some(Some(stats))) => stats,
            Some(Some(None)) | Some(None) => return 0,
            None => {
                set_last_error("no world pointer set");
                return 255;
            }
        };
        out_stats.write(FfiNavMeshStats2D {
            estimated_bytes: stats.estimated_bytes,
            vertex_count: stats.vertex_count,
            polygon_count: stats.polygon_count,
            bounds_min: FfiVec2::from(stats.bounds_min),
            bounds_max: FfiVec2::from(stats.bounds_max),
        });
        1
    })
}
