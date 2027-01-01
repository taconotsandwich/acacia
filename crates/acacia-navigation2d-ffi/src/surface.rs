//! The settings and lists of `NavMeshSurface2D` behind `NavMeshSurface2D.cs`.

use acacia_core::{Entity, Vector2};
use acacia_ffi_abi::{In, Out, slice};
use acacia_navigation::area_costs::AreaCostError;
use acacia_navigation_ffi::component::{
    FfiNavMeshSurface, read_list, read_settings, write_agent_types, write_settings,
};
use acacia_navigation2d::NavMeshSurface2D;
use acacia_scripting_core::checked_write::write_component;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};

use crate::agent::{vec2_from_ffi, vec2_to_ffi};

const OVERLAY_KEY: &str = "NavMeshSurface2D";
const MISSING_SURFACE: &str = "entity has no NavMeshSurface2D";

fn surface_to_ffi(surface: &NavMeshSurface2D) -> FfiNavMeshSurface {
    FfiNavMeshSurface::new(surface.area_override(), surface.collect_children())
}

fn write_surface(surface: &mut NavMeshSurface2D, data: FfiNavMeshSurface) -> Result<(), AreaCostError> {
    surface.set_area_override(data.area()?);
    surface.set_collect_children(data.collect_children != 0);
    Ok(())
}

/// Copy the settings of the entity's NavMeshSurface2D into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_surface2d_get(entity: FfiEntity, out: Out<'_, FfiNavMeshSurface>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_settings(entity, OVERLAY_KEY, MISSING_SURFACE, out, surface_to_ffi))
}

/// Overwrite the settings of the entity's NavMeshSurface2D, or change nothing when the
/// area is out of range. Its lists stay.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_surface2d_set(entity: FfiEntity, data: In<'_, FfiNavMeshSurface>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_settings(entity, OVERLAY_KEY, MISSING_SURFACE, data, write_surface))
}

/// Copy the agent types of the entity's NavMeshSurface2D into `out_ids` and their count
/// into `out_required`.
///
/// # Safety
///
/// `out_ids` points to `out_capacity` writable ids, or is null to ask only for
/// the count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_surface2d_get_agent_types(
    entity: FfiEntity,
    out_ids: *mut u32,
    out_capacity: u32,
    out_required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let read = |surface: &NavMeshSurface2D| surface.agent_type_ids().iter().map(|id| id.value()).collect();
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

/// Give the entity's NavMeshSurface2D the agent types at `ids`; none means every agent
/// type.
///
/// # Safety
///
/// `ids` points to `count` readable ids, or `count` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_surface2d_set_agent_types(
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
                NavMeshSurface2D::set_agent_type_ids,
            )
        }
    })
}

/// Copy the outline of the entity's NavMeshSurface2D into `out_points` and its length into
/// `out_required`.
///
/// # Safety
///
/// `out_points` points to `out_capacity` writable points, or is null to ask
/// only for the length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_surface2d_get_outline(
    entity: FfiEntity,
    out_points: *mut FfiVec2,
    out_capacity: u32,
    out_required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let read = |surface: &NavMeshSurface2D| surface.outline().iter().copied().map(vec2_to_ffi).collect();
        // SAFETY: the caller's contract for `out_points` is the one `read_list` asks for.
        unsafe {
            read_list(
                entity,
                OVERLAY_KEY,
                MISSING_SURFACE,
                out_points,
                out_capacity,
                out_required,
                read,
            )
        }
    })
}

/// Give the entity's NavMeshSurface2D the outline at `points`.
///
/// # Safety
///
/// `points` points to `count` readable points, or `count` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_surface2d_set_outline(
    entity: FfiEntity,
    points: *const FfiVec2,
    count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `points` as `count` readable points.
        let points: Vec<Vector2> = match unsafe { slice(points, count) } {
            Ok(points) => points.iter().copied().map(vec2_from_ffi).collect(),
            Err(err) => return report("points", err),
        };
        write_component::<NavMeshSurface2D, _, _>(
            Entity::from(entity),
            OVERLAY_KEY,
            MISSING_SURFACE,
            |_| {
                if points.iter().all(|point| point.is_finite()) {
                    Ok(points)
                } else {
                    Err("the outline must contain only finite points")
                }
            },
            NavMeshSurface2D::set_outline,
        )
    })
}
