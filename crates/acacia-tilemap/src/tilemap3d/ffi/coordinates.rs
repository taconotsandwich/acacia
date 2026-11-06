//! Cell, tilemap-local and world coordinates, and raycasts through the
//! cells. These read the committed component during deferred dispatch.

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};
use glam::IVec3;

use super::common::{HitOutputs, ffi_vec3, finite, global_transform, with_tilemap, write_cell};

/// Convert a world position to the cell that holds it, under the tilemap's
/// global transform and cell size. Pure math: cells outside the bounds are
/// returned, not clamped. `InvalidArgument` when the position is not
/// finite or the transform has no inverse.
///
/// # Safety
///
/// `out_cell` must point to three writable `i32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_world_to_tile(
    entity: FfiEntity,
    world_position: FfiVec3,
    out_cell: *mut i32,
) -> StatusCode {
    if out_cell.is_null() {
        set_last_error("null cell output pointer");
        return StatusCode::InvalidArgument;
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
        let Some(cell) = tilemap.world_to_tile(world_position, &transform) else {
            set_last_error("the tilemap's world transform has no inverse");
            return StatusCode::InvalidArgument;
        };
        unsafe { write_cell(out_cell, cell) };
        StatusCode::Ok
    })
}

/// Convert a cell to its world-space centre under the tilemap's global
/// transform and cell size. Pure math: cells outside the bounds are
/// accepted.
///
/// # Safety
///
/// `out_world_position` must be a valid, writable `FfiVec3` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_to_world(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    out_world_position: *mut FfiVec3,
) -> StatusCode {
    if out_world_position.is_null() {
        set_last_error("null world output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |world, e, tilemap| {
        let transform = match global_transform(world, e) {
            Ok(transform) => transform,
            Err(status) => return status,
        };
        let centre = tilemap.tile_to_world(IVec3::new(x, y, z), &transform);
        unsafe { *out_world_position = ffi_vec3(centre) };
        StatusCode::Ok
    })
}

/// Convert a tilemap-local position to the cell that holds it.
/// `InvalidArgument` when the position is not finite.
///
/// # Safety
///
/// `out_cell` must point to three writable `i32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_local_to_tile(
    entity: FfiEntity,
    local_position: FfiVec3,
    out_cell: *mut i32,
) -> StatusCode {
    if out_cell.is_null() {
        set_last_error("null cell output pointer");
        return StatusCode::InvalidArgument;
    }
    let local_position = match finite(local_position, "local position") {
        Ok(position) => position,
        Err(status) => return status,
    };
    with_tilemap(entity, |_, _, tilemap| {
        unsafe { write_cell(out_cell, tilemap.local_to_tile(local_position)) };
        StatusCode::Ok
    })
}

/// Convert a cell to its tilemap-local centre.
///
/// # Safety
///
/// `out_local_position` must be a valid, writable `FfiVec3` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_to_local(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    out_local_position: *mut FfiVec3,
) -> StatusCode {
    if out_local_position.is_null() {
        set_last_error("null local output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |_, _, tilemap| {
        let centre = tilemap.tile_to_local(IVec3::new(x, y, z));
        unsafe { *out_local_position = ffi_vec3(centre) };
        StatusCode::Ok
    })
}

/// Find the first occupied cell along the world ray from `origin` towards
/// `direction`, no further than `max_distance` world units. A hit writes
/// the cell, the face normal (three `i32`s each), the world distance, the
/// cell value and `out_found = 1`; a miss writes `out_found = 0` only, as
/// does a zero direction or a transform with no inverse.
///
/// # Safety
///
/// `out_cell` and `out_normal` must point to three writable `i32`s each;
/// the other outputs must be valid, writable pointers.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_tilemap3d_raycast(
    entity: FfiEntity,
    origin: FfiVec3,
    direction: FfiVec3,
    max_distance: f32,
    out_cell: *mut i32,
    out_normal: *mut i32,
    out_distance: *mut f32,
    out_tile: *mut i32,
    out_orientation: *mut u8,
    out_found: *mut u8,
) -> StatusCode {
    let outputs = HitOutputs {
        cell: out_cell,
        normal: out_normal,
        distance: out_distance,
        tile: out_tile,
        orientation: out_orientation,
        found: out_found,
    };
    if let Err(status) = outputs.check() {
        return status;
    }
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
        let hit = tilemap.raycast(origin, direction, max_distance, &transform);
        unsafe { outputs.write(hit) }
    })
}
