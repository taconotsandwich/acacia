use crate::{OverlapHit3D, PhysicsWorld3D};
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiVec3};

use super::{
    capsule_pose, physics_query_filter, quat_from_ffi_checked, require_positive,
    require_positive_vec3, validate_query, vec3_from_ffi_checked, FfiPhysicsQuery,
};

fn copy_overlaps_to_buf(hits: Vec<OverlapHit3D>, out_buf: *mut FfiEntity, buf_len: i32) -> i32 {
    let count = hits.len().min(buf_len as usize);
    for (i, hit) in hits.into_iter().take(count).enumerate() {
        unsafe {
            *out_buf.add(i) = FfiEntity::from(hit.entity);
        }
    }
    count as i32
}

/// Find all entities whose colliders overlap a sphere.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `buf_len` `FfiEntity`
/// elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_overlap_sphere(
    center: FfiVec3,
    radius: f32,
    query: FfiPhysicsQuery,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let center = match vec3_from_ffi_checked(center, "sphere center") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let radius = match require_positive(radius, "sphere radius") {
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
            .map(|pw| pw.overlap_sphere_query(center, radius, query))
    });

    match hits {
        Some(Some(hits)) => copy_overlaps_to_buf(hits, out_buf, buf_len),
        _ => 0,
    }
}

/// Find all entities whose colliders overlap a box.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `buf_len` `FfiEntity`
/// elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_overlap_box(
    center: FfiVec3,
    half_extents: FfiVec3,
    rotation: FfiQuat,
    query: FfiPhysicsQuery,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let center = match vec3_from_ffi_checked(center, "box center") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let half_extents = match require_positive_vec3(half_extents, "box half extents") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let rotation = match quat_from_ffi_checked(rotation, "box rotation") {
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
            .map(|pw| pw.overlap_box_query(center, half_extents, rotation, query))
    });

    match hits {
        Some(Some(hits)) => copy_overlaps_to_buf(hits, out_buf, buf_len),
        _ => 0,
    }
}

/// Find all entities whose colliders overlap a capsule defined by two
/// endpoints and a radius.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `buf_len` `FfiEntity`
/// elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_overlap_capsule(
    point_a: FfiVec3,
    point_b: FfiVec3,
    radius: f32,
    query: FfiPhysicsQuery,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    if vec3_from_ffi_checked(point_a, "capsule point A").is_err()
        || vec3_from_ffi_checked(point_b, "capsule point B").is_err()
    {
        return 0;
    }
    let radius = match require_positive(radius, "capsule radius") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query(query).is_err() {
        return 0;
    }

    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }

    let (center, half_height, rotation) = capsule_pose(point_a, point_b);
    let hits = super::with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld3D>()
            .map(|pw| pw.overlap_capsule_query(center, half_height, radius, rotation, query))
    });

    match hits {
        Some(Some(hits)) => copy_overlaps_to_buf(hits, out_buf, buf_len),
        _ => 0,
    }
}

/// Find all entities whose colliders contain a world-space point.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `buf_len` `FfiEntity`
/// elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_point_inside(
    point: FfiVec3,
    query: FfiPhysicsQuery,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let point = match vec3_from_ffi_checked(point, "point") {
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
            .map(|pw| pw.point_inside(point, query.layer_mask))
    });

    match hits {
        Some(Some(hits)) => copy_overlaps_to_buf(hits, out_buf, buf_len),
        _ => 0,
    }
}
