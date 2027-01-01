//! The settings and lists of `NavMeshSurface3D` behind `NavMeshSurface3D.cs`.

use acacia_ffi_abi::{In, Out};
use acacia_navigation::area_costs::AreaCostError;
use acacia_navigation_ffi::component::{
    FfiNavMeshSurface, read_list, read_settings, write_agent_types, write_settings,
};
use acacia_navigation3d::NavMeshSurface3D;
use acacia_scripting_core::{FfiEntity, StatusCode};

const OVERLAY_KEY: &str = "NavMeshSurface3D";
const MISSING_SURFACE: &str = "entity has no NavMeshSurface3D";

fn surface_to_ffi(surface: &NavMeshSurface3D) -> FfiNavMeshSurface {
    FfiNavMeshSurface::new(surface.area_override(), surface.collect_children())
}

fn write_surface(surface: &mut NavMeshSurface3D, data: FfiNavMeshSurface) -> Result<(), AreaCostError> {
    surface.set_area_override(data.area()?);
    surface.set_collect_children(data.collect_children != 0);
    Ok(())
}

/// Copy the settings of the entity's NavMeshSurface3D into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_surface3d_get(entity: FfiEntity, out: Out<'_, FfiNavMeshSurface>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_settings(entity, OVERLAY_KEY, MISSING_SURFACE, out, surface_to_ffi))
}

/// Overwrite the settings of the entity's NavMeshSurface3D, or change nothing when the
/// area is out of range. Its lists stay.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_surface3d_set(entity: FfiEntity, data: In<'_, FfiNavMeshSurface>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_settings(entity, OVERLAY_KEY, MISSING_SURFACE, data, write_surface))
}

/// Copy the agent types of the entity's NavMeshSurface3D into `out_ids` and their count
/// into `out_required`.
///
/// # Safety
///
/// `out_ids` points to `out_capacity` writable ids, or is null to ask only for
/// the count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_surface3d_get_agent_types(
    entity: FfiEntity,
    out_ids: *mut u32,
    out_capacity: u32,
    out_required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let read = |surface: &NavMeshSurface3D| surface.agent_type_ids().iter().map(|id| id.value()).collect();
        // SAFETY: the caller's contract for `out_ids` is the one `read_list` asks for.
        unsafe {
            read_list(
                entity,
                OVERLAY_KEY,
                MISSING_SURFACE,
                out_ids,
                out_capacity,
                out_required,
                read,
            )
        }
    })
}

/// Give the entity's NavMeshSurface3D the agent types at `ids`; none means every agent
/// type.
///
/// # Safety
///
/// `ids` points to `count` readable ids, or `count` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_surface3d_set_agent_types(
    entity: FfiEntity,
    ids: *const u32,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller's contract for `ids` is the one `write_agent_types` asks for.
        unsafe {
            write_agent_types(
                entity,
                OVERLAY_KEY,
                MISSING_SURFACE,
                ids,
                count,
                NavMeshSurface3D::set_agent_type_ids,
            )
        }
    })
}
