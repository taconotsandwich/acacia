//! FFI wrappers for the spatial container types in `acacia-collections`.
//!
//! Each spatial type (`SpatialMap2D`, `SpatialMap3D`, `KdTree2D`, `KdTree3D`,
//! `BvhTree2D`, `BvhTree3D`) is handed to C# as a
//! generational `u64` handle. The C# side owns the lifetime via the
//! `*_dispose` calls; a container leaks until it is disposed. A handle that
//! is not live (`0`, disposed, or never issued) finds nothing: every call
//! treats it as an empty answer, so it returns `0` or `false`, or does
//! nothing.
//!
//! All container methods specialize `T = u64` here. The C# side keeps each
//! element's value in a managed side table and stores the value's id here,
//! so a C# container holds any type; that work lives in the managed wrapper.

use acacia_core::engine::ToGlam;
use std::mem::MaybeUninit;

use crate::ffi_types::{FfiAabb3D, FfiNearestResult2D, FfiNearestResult3D, FfiRayHit, FfiRect};
use acacia_collections::{NearestResult2D, NearestResult3D, RayHit};
use acacia_core::{Aabb3D, Rect, Vector2, Vector3};
use acacia_ffi_abi::{slice, write_iter};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;

// ---------------------------------------------------------------------------
// Small conversion helpers
// ---------------------------------------------------------------------------

pub(crate) fn aabb_from_ffi(a: FfiAabb3D) -> Aabb3D {
    acacia_core::engine::aabb3d(a.min.to_glam(), a.max.to_glam())
}

pub(crate) fn rect_from_ffi(r: FfiRect) -> Rect {
    acacia_core::engine::rect_between(r.min.to_glam(), r.max.to_glam())
}

pub(crate) fn vec2_is_finite(v: Vector2) -> bool {
    v.x.is_finite() && v.y.is_finite()
}

pub(crate) fn vec3_is_finite(v: Vector3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

pub(crate) fn validate_aabb(a: FfiAabb3D) -> bool {
    if !vec3_is_finite(a.min) || !vec3_is_finite(a.max) {
        set_last_error("AABB bounds must contain only finite values");
        return false;
    }
    if a.min.x > a.max.x || a.min.y > a.max.y || a.min.z > a.max.z {
        set_last_error("AABB min must be <= max componentwise");
        return false;
    }
    true
}

pub(crate) fn validate_rect(r: FfiRect) -> bool {
    if !vec2_is_finite(r.min) || !vec2_is_finite(r.max) {
        set_last_error("rect bounds must contain only finite values");
        return false;
    }
    if r.min.x > r.max.x || r.min.y > r.max.y {
        set_last_error("rect min must be <= max componentwise");
        return false;
    }
    true
}

/// Reads `count` `(bounds, value)` pairs from parallel arrays, checking
/// every box with `validate` before any is used so a batch is taken whole or
/// not at all. Returns `None` with the last error set when `count` is
/// negative, an input is null or misaligned while `count > 0`, or a box is
/// invalid; `name` names the box array in the error.
///
/// # Safety
///
/// `bounds` is null or points to `count` readable `F` values, and `values`
/// is null or points to `count` readable `u64` values.
pub(crate) unsafe fn read_pairs<'a, F: Copy + 'a, B: 'a>(
    name: &'static str,
    bounds: *const F,
    values: *const u64,
    count: i32,
    validate: fn(F) -> bool,
    convert: fn(F) -> B,
) -> Option<impl Iterator<Item = (B, u64)> + 'a> {
    // SAFETY: the caller passes `bounds` as `count` readable boxes.
    let bounds: &'a [F] = match unsafe { slice(bounds, count) } {
        Ok(bounds) => bounds,
        Err(err) => {
            report(name, err);
            return None;
        }
    };
    // SAFETY: the caller passes `values` as `count` readable values.
    let values: &'a [u64] = match unsafe { slice(values, count) } {
        Ok(values) => values,
        Err(err) => {
            report("values", err);
            return None;
        }
    };
    if !bounds.iter().all(|b| validate(*b)) {
        return None;
    }
    Some(bounds.iter().zip(values).map(move |(b, v)| (convert(*b), *v)))
}

/// Whether a ray is one the containers can cast: a finite origin, a finite
/// non-zero direction and a finite positive reach, with the last error set
/// when it is not.
pub(crate) fn validate_ray_3d(origin: Vector3, direction: Vector3, max_distance: f32) -> bool {
    validate_ray(
        vec3_is_finite(origin),
        vec3_is_finite(direction) && direction != Vector3::ZERO,
        max_distance,
    )
}

/// [`validate_ray_3d`] for a ray in the plane.
pub(crate) fn validate_ray_2d(origin: Vector2, direction: Vector2, max_distance: f32) -> bool {
    validate_ray(
        vec2_is_finite(origin),
        vec2_is_finite(direction) && direction != Vector2::ZERO,
        max_distance,
    )
}

fn validate_ray(origin_is_finite: bool, direction_is_usable: bool, max_distance: f32) -> bool {
    if !origin_is_finite {
        set_last_error("ray origin must contain only finite values");
        return false;
    }
    if !direction_is_usable {
        set_last_error("ray direction must be finite and non-zero");
        return false;
    }
    if !max_distance.is_finite() || max_distance <= 0.0 {
        set_last_error("max distance must be finite and positive");
        return false;
    }
    true
}

pub(crate) fn ray_hit_to_ffi(hit: RayHit<'_, u64>) -> FfiRayHit {
    FfiRayHit {
        value: *hit.value,
        distance: hit.distance,
    }
}

pub(crate) fn nearest_3d_to_ffi(r: NearestResult3D<'_, u64>) -> FfiNearestResult3D {
    FfiNearestResult3D {
        value: *r.value,
        position: r.position,
        distance_sq: r.distance_sq,
    }
}

pub(crate) fn nearest_2d_to_ffi(r: NearestResult2D<'_, u64>) -> FfiNearestResult2D {
    FfiNearestResult2D {
        value: *r.value,
        position: r.position,
        distance_sq: r.distance_sq,
    }
}

pub(crate) fn validate_non_negative_radius(radius: f32) -> bool {
    if !radius.is_finite() || radius < 0.0 {
        set_last_error("radius must be finite and non-negative");
        return false;
    }
    true
}

/// Writes `items` into the front of `out` until it is full and returns how
/// many items there are in all, clamped to `i32::MAX`: a count above
/// `out.len()` tells the caller that some did not fit.
pub(crate) fn fill<T>(out: &mut [MaybeUninit<T>], items: impl IntoIterator<Item = T>) -> i32 {
    let mut items = items.into_iter();
    let written = write_iter(out, items.by_ref());
    written.saturating_add(items.count()).min(i32::MAX as usize) as i32
}

mod spatial_map;
pub use spatial_map::{
    acacia_collections_spatial_map2d_clear, acacia_collections_spatial_map2d_dispose,
    acacia_collections_spatial_map2d_insert, acacia_collections_spatial_map2d_insert_batch,
    acacia_collections_spatial_map2d_len, acacia_collections_spatial_map2d_nearest,
    acacia_collections_spatial_map2d_new, acacia_collections_spatial_map2d_query_circle,
    acacia_collections_spatial_map2d_query_point, acacia_collections_spatial_map2d_query_rect,
    acacia_collections_spatial_map2d_raycast, acacia_collections_spatial_map2d_rebuild,
    acacia_collections_spatial_map2d_remove, acacia_collections_spatial_map2d_update,
    acacia_collections_spatial_map3d_clear, acacia_collections_spatial_map3d_dispose,
    acacia_collections_spatial_map3d_insert, acacia_collections_spatial_map3d_insert_batch,
    acacia_collections_spatial_map3d_len, acacia_collections_spatial_map3d_nearest,
    acacia_collections_spatial_map3d_new, acacia_collections_spatial_map3d_query_aabb,
    acacia_collections_spatial_map3d_query_frustum, acacia_collections_spatial_map3d_query_point,
    acacia_collections_spatial_map3d_query_sphere, acacia_collections_spatial_map3d_raycast,
    acacia_collections_spatial_map3d_rebuild, acacia_collections_spatial_map3d_remove,
    acacia_collections_spatial_map3d_update,
};

mod kd_tree;
pub use kd_tree::{
    acacia_collections_kd_tree2d_build, acacia_collections_kd_tree2d_dispose, acacia_collections_kd_tree2d_k_nearest,
    acacia_collections_kd_tree2d_len, acacia_collections_kd_tree2d_nearest, acacia_collections_kd_tree2d_within_radius,
    acacia_collections_kd_tree3d_build, acacia_collections_kd_tree3d_dispose, acacia_collections_kd_tree3d_k_nearest,
    acacia_collections_kd_tree3d_len, acacia_collections_kd_tree3d_nearest, acacia_collections_kd_tree3d_within_radius,
};

mod bvh_tree;
pub use bvh_tree::{
    acacia_collections_bvh_tree2d_build, acacia_collections_bvh_tree2d_clear, acacia_collections_bvh_tree2d_dispose,
    acacia_collections_bvh_tree2d_insert, acacia_collections_bvh_tree2d_insert_batch,
    acacia_collections_bvh_tree2d_len, acacia_collections_bvh_tree2d_nearest,
    acacia_collections_bvh_tree2d_query_circle, acacia_collections_bvh_tree2d_query_point,
    acacia_collections_bvh_tree2d_query_rect, acacia_collections_bvh_tree2d_raycast,
    acacia_collections_bvh_tree2d_raycast_all, acacia_collections_bvh_tree2d_rebuild,
    acacia_collections_bvh_tree2d_remove, acacia_collections_bvh_tree2d_update, acacia_collections_bvh_tree3d_build,
    acacia_collections_bvh_tree3d_clear, acacia_collections_bvh_tree3d_dispose, acacia_collections_bvh_tree3d_insert,
    acacia_collections_bvh_tree3d_insert_batch, acacia_collections_bvh_tree3d_len,
    acacia_collections_bvh_tree3d_nearest, acacia_collections_bvh_tree3d_query_aabb,
    acacia_collections_bvh_tree3d_query_point, acacia_collections_bvh_tree3d_query_sphere,
    acacia_collections_bvh_tree3d_raycast, acacia_collections_bvh_tree3d_raycast_all,
    acacia_collections_bvh_tree3d_rebuild, acacia_collections_bvh_tree3d_remove, acacia_collections_bvh_tree3d_update,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-collections-ffi",
    exports: [
        acacia_collections_spatial_map3d_new,
        acacia_collections_spatial_map3d_dispose,
        acacia_collections_spatial_map3d_insert,
        acacia_collections_spatial_map3d_remove,
        acacia_collections_spatial_map3d_update,
        acacia_collections_spatial_map3d_clear,
        acacia_collections_spatial_map3d_rebuild,
        acacia_collections_spatial_map3d_len,
        acacia_collections_spatial_map3d_query_aabb,
        acacia_collections_spatial_map3d_query_sphere,
        acacia_collections_spatial_map3d_insert_batch,
        acacia_collections_spatial_map3d_query_frustum,
        acacia_collections_spatial_map3d_query_point,
        acacia_collections_spatial_map3d_raycast,
        acacia_collections_spatial_map3d_nearest,
        acacia_collections_spatial_map2d_new,
        acacia_collections_spatial_map2d_dispose,
        acacia_collections_spatial_map2d_insert,
        acacia_collections_spatial_map2d_insert_batch,
        acacia_collections_spatial_map2d_remove,
        acacia_collections_spatial_map2d_update,
        acacia_collections_spatial_map2d_clear,
        acacia_collections_spatial_map2d_rebuild,
        acacia_collections_spatial_map2d_len,
        acacia_collections_spatial_map2d_query_rect,
        acacia_collections_spatial_map2d_query_circle,
        acacia_collections_spatial_map2d_query_point,
        acacia_collections_spatial_map2d_raycast,
        acacia_collections_spatial_map2d_nearest,
        acacia_collections_kd_tree3d_build,
        acacia_collections_kd_tree3d_dispose,
        acacia_collections_kd_tree3d_len,
        acacia_collections_kd_tree3d_nearest,
        acacia_collections_kd_tree3d_k_nearest,
        acacia_collections_kd_tree3d_within_radius,
        acacia_collections_kd_tree2d_build,
        acacia_collections_kd_tree2d_dispose,
        acacia_collections_kd_tree2d_len,
        acacia_collections_kd_tree2d_nearest,
        acacia_collections_kd_tree2d_k_nearest,
        acacia_collections_kd_tree2d_within_radius,
        acacia_collections_bvh_tree3d_build,
        acacia_collections_bvh_tree3d_dispose,
        acacia_collections_bvh_tree3d_len,
        acacia_collections_bvh_tree3d_insert,
        acacia_collections_bvh_tree3d_remove,
        acacia_collections_bvh_tree3d_update,
        acacia_collections_bvh_tree3d_clear,
        acacia_collections_bvh_tree3d_rebuild,
        acacia_collections_bvh_tree3d_query_aabb,
        acacia_collections_bvh_tree3d_raycast,
        acacia_collections_bvh_tree3d_raycast_all,
        acacia_collections_bvh_tree3d_insert_batch,
        acacia_collections_bvh_tree3d_query_sphere,
        acacia_collections_bvh_tree3d_query_point,
        acacia_collections_bvh_tree3d_nearest,
        acacia_collections_bvh_tree2d_build,
        acacia_collections_bvh_tree2d_dispose,
        acacia_collections_bvh_tree2d_len,
        acacia_collections_bvh_tree2d_insert,
        acacia_collections_bvh_tree2d_insert_batch,
        acacia_collections_bvh_tree2d_remove,
        acacia_collections_bvh_tree2d_update,
        acacia_collections_bvh_tree2d_clear,
        acacia_collections_bvh_tree2d_rebuild,
        acacia_collections_bvh_tree2d_query_rect,
        acacia_collections_bvh_tree2d_query_circle,
        acacia_collections_bvh_tree2d_query_point,
        acacia_collections_bvh_tree2d_raycast,
        acacia_collections_bvh_tree2d_raycast_all,
        acacia_collections_bvh_tree2d_nearest,
    ],
}

pub fn register() {
    retain_domain_ffi_exports();
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

pub mod ffi_types {
    use acacia_core::{Vector2, Vector3};

    include!("ffi_types_collections.rs");
}
