use acacia_core::{Quaternion, Vector3};
use acacia_ffi_abi::{ArgError, In, Out};
use acacia_physics3d::{ColliderShape3D, PhysicsWorld3D};
use acacia_scripting_core::{FfiBool, FfiQuat, FfiVec3, report};

use acacia_scripting_core::ffi::validation::{
    require_finite_vec3, require_non_negative, require_non_zero_quat, require_non_zero_vec3, require_positive,
    require_positive_vec3,
};

use super::{physics_query_filter, validate_query};
use crate::collider::ShapeArgs;
use crate::ffi_types::{FfiColliderShape3D, FfiPhysicsQueryFfi, FfiRaycastHitFfi};

/// Cast a sphere along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
/// A null `out_hit` is refused with `FfiBool::FALSE`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_spherecast(
    origin: FfiVec3,
    radius: f32,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQueryFfi,
    out_hit: Out<'_, FfiRaycastHitFfi>,
) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FfiBool::FALSE;
        }

        let origin = match require_finite_vec3(Vector3::from(origin), "spherecast origin") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let radius = match require_positive(radius, "spherecast radius") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let direction = match require_non_zero_vec3(Vector3::from(direction), "spherecast direction") {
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

        let shape = ColliderShape3D::Sphere { radius };
        let result = super::with_world(|world| {
            let query = match physics_query_filter(world, query) {
                Ok(value) => value,
                Err(_) => return None,
            };
            world.get_resource::<PhysicsWorld3D>()?.shape_cast(
                &shape,
                origin,
                Quaternion::IDENTITY,
                direction,
                max_dist,
                query,
            )
        });

        if let Some(Some(hit)) = result {
            out_hit.write(hit.into());
            FfiBool::TRUE
        } else {
            FfiBool::FALSE
        }
    })
}

/// Cast a box along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
/// A null `out_hit` is refused with `FfiBool::FALSE`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_boxcast(
    center: FfiVec3,
    half_extents: FfiVec3,
    rotation: FfiQuat,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQueryFfi,
    out_hit: Out<'_, FfiRaycastHitFfi>,
) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FfiBool::FALSE;
        }

        let center = match require_finite_vec3(Vector3::from(center), "boxcast center") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let half_extents = match require_positive_vec3(Vector3::from(half_extents), "boxcast half extents") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let rotation = match require_non_zero_quat(Quaternion::from(rotation), "boxcast rotation") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let direction = match require_non_zero_vec3(Vector3::from(direction), "boxcast direction") {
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

        let shape = ColliderShape3D::Box { half_extents };
        let result = super::with_world(|world| {
            let query = match physics_query_filter(world, query) {
                Ok(value) => value,
                Err(_) => return None,
            };
            world
                .get_resource::<PhysicsWorld3D>()?
                .shape_cast(&shape, center, rotation, direction, max_dist, query)
        });

        if let Some(Some(hit)) = result {
            out_hit.write(hit.into());
            FfiBool::TRUE
        } else {
            FfiBool::FALSE
        }
    })
}

/// Cast a rotated capsule along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
/// A null `out_hit` is refused with `FfiBool::FALSE`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_capsulecast(
    center: FfiVec3,
    half_height: f32,
    radius: f32,
    rotation: FfiQuat,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQueryFfi,
    out_hit: Out<'_, FfiRaycastHitFfi>,
) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FfiBool::FALSE;
        }

        let center = match require_finite_vec3(Vector3::from(center), "capsulecast center") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let half_height = match require_non_negative(half_height, "capsule half height") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let radius = match require_positive(radius, "capsule radius") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let rotation = match require_non_zero_quat(Quaternion::from(rotation), "capsulecast rotation") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let direction = match require_non_zero_vec3(Vector3::from(direction), "capsulecast direction") {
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

        let shape = ColliderShape3D::Capsule { half_height, radius };
        let result = super::with_world(|world| {
            let query = match physics_query_filter(world, query) {
                Ok(value) => value,
                Err(_) => return None,
            };
            world
                .get_resource::<PhysicsWorld3D>()?
                .shape_cast(&shape, center, rotation, direction, max_dist, query)
        });

        if let Some(Some(hit)) = result {
            out_hit.write(hit.into());
            FfiBool::TRUE
        } else {
            FfiBool::FALSE
        }
    })
}

/// Cast a collider shape along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
/// A null `out_hit` is refused with `FfiBool::FALSE`.
///
/// # Safety
///
/// Each shape buffer pointer comes with its count of readable values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_physics3d_shapecast(
    shape: In<'_, FfiColliderShape3D>,
    points: *const Vector3,
    point_count: i32,
    indices: *const u32,
    index_count: i32,
    heights: *const f32,
    height_count: i32,
    origin: FfiVec3,
    rotation: FfiQuat,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQueryFfi,
    out_hit: Out<'_, FfiRaycastHitFfi>,
) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FfiBool::FALSE;
        }

        // SAFETY: the caller passes each shape buffer with its count.
        let args = unsafe { ShapeArgs::read(shape, points, point_count, indices, index_count, heights, height_count) };
        let shape = match args.and_then(|args| args.to_shape()) {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let origin = match require_finite_vec3(Vector3::from(origin), "shapecast origin") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let rotation = match require_non_zero_quat(Quaternion::from(rotation), "shapecast rotation") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let direction = match require_non_zero_vec3(Vector3::from(direction), "shapecast direction") {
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
                .shape_cast(&shape, origin, rotation, direction, max_dist, query)
        });

        if let Some(Some(hit)) = result {
            out_hit.write(hit.into());
            FfiBool::TRUE
        } else {
            FfiBool::FALSE
        }
    })
}
