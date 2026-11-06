use crate::PhysicsWorld3D;
use acacia_scripting_core::{FfiBool, FfiVec3};

use super::{
    FfiPhysicsQuery, FfiRaycastHit, copy_hits_to_buf, nonzero_vec3_from_ffi_checked,
    physics_query_filter, require_non_negative, validate_query, vec3_from_ffi_checked, write_hit,
};

/// Cast a ray and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
///
/// # Safety
///
/// `out_hit` must point to a valid, writable `FfiRaycastHit`, or be null (in
/// which case `FfiBool::FALSE` is always returned).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_raycast(
    origin: FfiVec3,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQuery,
    out_hit: *mut FfiRaycastHit,
) -> FfiBool {
    if out_hit.is_null() {
        return FfiBool::FALSE;
    }

    let origin = match vec3_from_ffi_checked(origin, "ray origin") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec3_from_ffi_checked(direction, "ray direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query(query).is_err() {
        return FfiBool::FALSE;
    }

    let result = super::with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld3D>()?
            .raycast_query(origin, direction, max_dist, query)
    });

    if let Some(Some(hit)) = result {
        write_hit(out_hit, hit);
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Cast a ray and collect all hits into the caller-provided buffer.
///
/// Returns the number of hits written (capped at `buf_len`). If `out_buf` is
/// null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `buf_len`
/// `FfiRaycastHit` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_raycast_all(
    origin: FfiVec3,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQuery,
    out_buf: *mut FfiRaycastHit,
    buf_len: i32,
) -> i32 {
    let origin = match vec3_from_ffi_checked(origin, "ray origin") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let direction = match nonzero_vec3_from_ffi_checked(direction, "ray direction") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query(query).is_err() {
        return 0;
    }

    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let hits = super::with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld3D>()
            .map(|pw| pw.raycast_all_query(origin, direction, max_dist, query))
    });

    match hits {
        Some(Some(hits)) => copy_hits_to_buf(hits, out_buf, buf_len),
        _ => 0,
    }
}
