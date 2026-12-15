use acacia_physics3d::{OverlapHit3D, PhysicsWorld3D};
use acacia_scripting_core::abi::{out_slice, write_iter};
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiVec3, report};
use core::mem::MaybeUninit;

use acacia_scripting_core::ffi::validation::{
    require_finite_vec3, require_non_zero_quat, require_positive, require_positive_vec3,
};
use glam::{Quat, Vec3};

use crate::ffi_types::FfiPhysicsQueryFfi;

use super::{capsule_pose, physics_query_filter, validate_query};

/// Writes as many overlapped entities as fit into `out`.
fn fill_entities(out: &mut [MaybeUninit<FfiEntity>], hits: Vec<OverlapHit3D>) -> i32 {
    write_iter(out, hits.into_iter().map(|hit| FfiEntity::from(hit.entity))) as i32
}

/// Find all entities whose colliders overlap a sphere.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// Unless `buf_len` is zero or negative, `out_buf` must point to `buf_len`
/// writable `FfiEntity` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics3d_overlap_sphere(
    center: FfiVec3,
    radius: f32,
    query: FfiPhysicsQueryFfi,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let center = match require_finite_vec3(Vec3::from(center), "sphere center") {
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

        // SAFETY: C# passes `out_buf` as `buf_len` writable entities.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        if out.is_empty() {
            return 0;
        }

        let hits = super::with_world(|world| {
            let query = match physics_query_filter(world, query) {
                Ok(value) => value,
                Err(_) => return None,
            };
            world
                .get_resource::<PhysicsWorld3D>()
                .map(|pw| pw.overlap_sphere(center, radius, query))
        });

        match hits {
            Some(Some(hits)) => fill_entities(out, hits),
            _ => 0,
        }
    })
}

/// Find all entities whose colliders overlap a box.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// Unless `buf_len` is zero or negative, `out_buf` must point to `buf_len`
/// writable `FfiEntity` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics3d_overlap_box(
    center: FfiVec3,
    half_extents: FfiVec3,
    rotation: FfiQuat,
    query: FfiPhysicsQueryFfi,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let center = match require_finite_vec3(Vec3::from(center), "box center") {
            Ok(value) => value,
            Err(_) => return 0,
        };
        let half_extents = match require_positive_vec3(Vec3::from(half_extents), "box half extents") {
            Ok(value) => value,
            Err(_) => return 0,
        };
        let rotation = match require_non_zero_quat(Quat::from(rotation), "box rotation") {
            Ok(value) => value,
            Err(_) => return 0,
        };
        if validate_query(query).is_err() {
            return 0;
        }

        // SAFETY: C# passes `out_buf` as `buf_len` writable entities.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        if out.is_empty() {
            return 0;
        }

        let hits = super::with_world(|world| {
            let query = match physics_query_filter(world, query) {
                Ok(value) => value,
                Err(_) => return None,
            };
            world
                .get_resource::<PhysicsWorld3D>()
                .map(|pw| pw.overlap_box(center, half_extents, rotation, query))
        });

        match hits {
            Some(Some(hits)) => fill_entities(out, hits),
            _ => 0,
        }
    })
}

/// Find all entities whose colliders overlap a capsule defined by two
/// endpoints and a radius.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// Unless `buf_len` is zero or negative, `out_buf` must point to `buf_len`
/// writable `FfiEntity` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics3d_overlap_capsule(
    point_a: FfiVec3,
    point_b: FfiVec3,
    radius: f32,
    query: FfiPhysicsQueryFfi,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        if require_finite_vec3(Vec3::from(point_a), "capsule point A").is_err()
            || require_finite_vec3(Vec3::from(point_b), "capsule point B").is_err()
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

        // SAFETY: C# passes `out_buf` as `buf_len` writable entities.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        if out.is_empty() {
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
                .map(|pw| pw.overlap_capsule(center, half_height, radius, rotation, query))
        });

        match hits {
            Some(Some(hits)) => fill_entities(out, hits),
            _ => 0,
        }
    })
}

/// Find all entities whose colliders contain a world-space point.
///
/// Returns the number of entities written (capped at `buf_len`). If `out_buf`
/// is null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// Unless `buf_len` is zero or negative, `out_buf` must point to `buf_len`
/// writable `FfiEntity` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics3d_point_inside(
    point: FfiVec3,
    query: FfiPhysicsQueryFfi,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let point = match require_finite_vec3(Vec3::from(point), "point") {
            Ok(value) => value,
            Err(_) => return 0,
        };
        if validate_query(query).is_err() {
            return 0;
        }

        // SAFETY: C# passes `out_buf` as `buf_len` writable entities.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        if out.is_empty() {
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
            Some(Some(hits)) => fill_entities(out, hits),
            _ => 0,
        }
    })
}
