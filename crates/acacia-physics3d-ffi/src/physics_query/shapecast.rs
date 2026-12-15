use acacia_physics3d::PhysicsWorld3D;
use acacia_physics3d::queries::QueryShape3D;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::{FfiBool, FfiQuat, FfiVec3, report};
use glam::Quat;

use acacia_scripting_core::ffi::validation::{
    require_finite_vec3, require_non_negative, require_non_zero_quat, require_non_zero_vec3, require_positive,
    require_positive_vec3,
};
use glam::Vec3;

use crate::ffi_types::{FfiPhysicsQueryFfi, FfiQueryShape3DFfi, FfiRaycastHitFfi};

use super::depenetration::query_shape_from_ffi;
use super::{physics_query_filter, validate_query};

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
    acacia_scripting_core::abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FfiBool::FALSE;
        }

        let origin = match require_finite_vec3(Vec3::from(origin), "spherecast origin") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let radius = match require_positive(radius, "spherecast radius") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let direction = match require_non_zero_vec3(Vec3::from(direction), "spherecast direction") {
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

        let shape = QueryShape3D::Sphere { radius };
        let result = super::with_world(|world| {
            let query = match physics_query_filter(world, query) {
                Ok(value) => value,
                Err(_) => return None,
            };
            world.get_resource::<PhysicsWorld3D>()?.shape_cast(
                &shape,
                origin,
                Quat::IDENTITY,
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
    acacia_scripting_core::abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FfiBool::FALSE;
        }

        let center = match require_finite_vec3(Vec3::from(center), "boxcast center") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let half_extents = match require_positive_vec3(Vec3::from(half_extents), "boxcast half extents") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let rotation = match require_non_zero_quat(Quat::from(rotation), "boxcast rotation") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let direction = match require_non_zero_vec3(Vec3::from(direction), "boxcast direction") {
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

        let shape = QueryShape3D::Box { half_extents };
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
    acacia_scripting_core::abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FfiBool::FALSE;
        }

        let center = match require_finite_vec3(Vec3::from(center), "capsulecast center") {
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
        let rotation = match require_non_zero_quat(Quat::from(rotation), "capsulecast rotation") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let direction = match require_non_zero_vec3(Vec3::from(direction), "capsulecast direction") {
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

        let shape = QueryShape3D::Capsule { half_height, radius };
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

/// Cast a 3D query shape along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
/// A null `out_hit` is refused with `FfiBool::FALSE`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_shapecast(
    shape: FfiQueryShape3DFfi,
    origin: FfiVec3,
    rotation: FfiQuat,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQueryFfi,
    out_hit: Out<'_, FfiRaycastHitFfi>,
) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FfiBool::FALSE;
        }

        let shape = match query_shape_from_ffi(shape) {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let origin = match require_finite_vec3(Vec3::from(origin), "shapecast origin") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let rotation = match require_non_zero_quat(Quat::from(rotation), "shapecast rotation") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let direction = match require_non_zero_vec3(Vec3::from(direction), "shapecast direction") {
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
