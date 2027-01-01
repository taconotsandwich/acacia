//! Cell, tilemap-local and world coordinates, and raycasts through the
//! cells. These read the committed component during deferred dispatch.

use acacia_core::Vector3Int;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ffi_abi::{ArgError, Out, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};

use crate::common::{HitOutputs, ffi_vec3, finite, global_transform, with_tilemap, write_cells};

/// Convert a world position to the cell that holds it, under the tilemap's
/// global transform and cell size. Pure math: cells outside the bounds are
/// returned, not clamped. `InvalidArgument` when the position is not
/// finite or the transform has no inverse.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_world_to_tile(
    entity: FfiEntity,
    world_position: FfiVec3,
    out_cell: Out<'_, [i32; 3]>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_cell.is_null() {
            return report("out_cell", ArgError::Null { len: None });
        }
        let world_position = match finite(world_position, "world position") {
            Ok(position) => position,
            Err(status) => return status,
        };
        with_tilemap(entity, |world, e, tilemap| {
            let transform = match global_transform(world, e) {
                Ok(transform) => transform,
                Err(status) => return status,
            };
            let Some(cell) =
                acacia_tilemap3d::engine::tilemap_3d_world_to_tile(tilemap, world_position.to_glam(), &transform)
            else {
                set_last_error("the tilemap's world transform has no inverse");
                return StatusCode::InvalidArgument;
            };
            out_cell.write(cell.to_array());
            StatusCode::Ok
        })
    })
}

/// Convert a cell to its world-space centre under the tilemap's global
/// transform and cell size. Pure math: cells outside the bounds are
/// accepted.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_to_world(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    out_world_position: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_world_position.is_null() {
            return report("out_world_position", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, e, tilemap| {
            let transform = match global_transform(world, e) {
                Ok(transform) => transform,
                Err(status) => return status,
            };
            let centre = acacia_tilemap3d::engine::tilemap_3d_tile_to_world(
                tilemap,
                Vector3Int::new(x, y, z).to_glam(),
                &transform,
            );
            out_world_position.write(ffi_vec3(centre.to_script()));
            StatusCode::Ok
        })
    })
}

/// Convert a tilemap-local position to the cell that holds it.
/// `InvalidArgument` when the position is not finite.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_local_to_tile(
    entity: FfiEntity,
    local_position: FfiVec3,
    out_cell: Out<'_, [i32; 3]>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_cell.is_null() {
            return report("out_cell", ArgError::Null { len: None });
        }
        let local_position = match finite(local_position, "local position") {
            Ok(position) => position,
            Err(status) => return status,
        };
        with_tilemap(entity, |_, _, tilemap| {
            out_cell.write(tilemap.local_to_tile(local_position).to_array());
            StatusCode::Ok
        })
    })
}

/// Convert a cell to its tilemap-local centre.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_to_local(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    out_local_position: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_local_position.is_null() {
            return report("out_local_position", ArgError::Null { len: None });
        }
        with_tilemap(entity, |_, _, tilemap| {
            let centre = tilemap.tile_to_local(Vector3Int::new(x, y, z));
            out_local_position.write(ffi_vec3(centre));
            StatusCode::Ok
        })
    })
}

/// Find the first occupied cell along the world ray from `origin` towards
/// `direction`, no further than `max_distance` world units. A hit writes
/// the cell, the face normal (three `i32`s each), the world distance, the
/// cell value and `out_found = 1`; a miss writes `out_found = 0` only, as
/// does a zero direction or a transform with no inverse.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_tilemap3d_raycast(
    entity: FfiEntity,
    origin: FfiVec3,
    direction: FfiVec3,
    max_distance: f32,
    out_cell: Out<'_, [i32; 3]>,
    out_normal: Out<'_, [i32; 3]>,
    out_distance: Out<'_, f32>,
    out_tile: Out<'_, i32>,
    out_orientation: Out<'_, u8>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let outputs = match HitOutputs::new(out_cell, out_normal, out_distance, out_tile, out_orientation, out_found) {
            Ok(outputs) => outputs,
            Err(status) => return status,
        };
        let ray = finite(origin, "ray origin").and_then(|origin| {
            let direction = finite(direction, "ray direction")?;
            if max_distance.is_nan() || max_distance < 0.0 {
                set_last_error(&format!("max distance {max_distance} is not zero or more"));
                return Err(StatusCode::InvalidArgument);
            }
            Ok((origin, direction))
        });
        let (origin, direction) = match ray {
            Ok(ray) => ray,
            Err(status) => return status,
        };
        with_tilemap(entity, |world, e, tilemap| {
            let transform = match global_transform(world, e) {
                Ok(transform) => transform,
                Err(status) => return status,
            };
            outputs.write(acacia_tilemap3d::engine::tilemap_3d_raycast(
                tilemap,
                origin.to_glam(),
                direction.to_glam(),
                max_distance,
                &transform,
            ))
        })
    })
}

/// Read the cells around `(x, y, z)` as `x, y, z` triples, in the order
/// `Tilemap3D::neighbors` gives: the ones sharing a face, then the ones
/// sharing only an edge, at most 10. `out_count` always receives the count;
/// the cells are copied into `out_cells` only when `capacity` cells fit them
/// all. Pure math: cells outside the bounds are listed.
///
/// # Safety
///
/// `out_cells` must point to `capacity * 3` writable `i32`s; it may be null
/// only when `capacity` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_neighbors(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    out_cells: *mut i32,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_cells` as `capacity` writable `x, y, z` triples
        // of `i32`, or null with a zero capacity.
        let out_cells = match unsafe { out_slice(out_cells.cast::<[i32; 3]>(), capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_cells", err),
        };
        with_tilemap(entity, |_, _, tilemap| {
            write_cells(tilemap.neighbors(Vector3Int::new(x, y, z)), out_cells, out_count)
        })
    })
}
