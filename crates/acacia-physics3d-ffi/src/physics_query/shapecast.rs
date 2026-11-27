use acacia_physics3d::PhysicsWorld3D;
use acacia_physics3d::queries::QueryShape3D;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::{FfiBool, FfiQuat, FfiVec3, report};
use glam::Quat;

use super::{
    FfiPhysicsQuery, FfiRaycastHit, capsule_pose, nonzero_vec3_from_ffi_checked,
    physics_query_filter, quat_from_ffi_checked, require_non_negative, require_positive,
    require_positive_vec3, validate_query, vec3_from_ffi_checked,
};

/// Cast a sphere along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
/// A null `out_hit` is refused with `FfiBool::FALSE`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_spherecast(
    origin: FfiVec3,
    radius: f32,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQuery,
    out_hit: Out<'_, FfiRaycastHit>,
) -> FfiBool {
    if out_hit.is_null() {
        report("out_hit", ArgError::Null { len: None });
        return FfiBool::FALSE;
    }

    let origin = match vec3_from_ffi_checked(origin, "spherecast origin") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let radius = match require_positive(radius, "spherecast radius") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec3_from_ffi_checked(direction, "spherecast direction") {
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
        world.get_resource::<PhysicsWorld3D>()?.shapecast_query(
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
}

/// Cast a box along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
/// A null `out_hit` is refused with `FfiBool::FALSE`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_boxcast(
    center: FfiVec3,
    half_extents: FfiVec3,
    rotation: FfiQuat,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQuery,
    out_hit: Out<'_, FfiRaycastHit>,
) -> FfiBool {
    if out_hit.is_null() {
        report("out_hit", ArgError::Null { len: None });
        return FfiBool::FALSE;
    }

    let center = match vec3_from_ffi_checked(center, "boxcast center") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let half_extents = match require_positive_vec3(half_extents, "boxcast half extents") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let rotation = match quat_from_ffi_checked(rotation, "boxcast rotation") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec3_from_ffi_checked(direction, "boxcast direction") {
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
            .shapecast_query(&shape, center, rotation, direction, max_dist, query)
    });

    if let Some(Some(hit)) = result {
        out_hit.write(hit.into());
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Cast a capsule along a direction and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
/// A null `out_hit` is refused with `FfiBool::FALSE`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics_capsulecast(
    point_a: FfiVec3,
    point_b: FfiVec3,
    radius: f32,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQuery,
    out_hit: Out<'_, FfiRaycastHit>,
) -> FfiBool {
    if out_hit.is_null() {
        report("out_hit", ArgError::Null { len: None });
        return FfiBool::FALSE;
    }

    if vec3_from_ffi_checked(point_a, "capsule point A").is_err()
        || vec3_from_ffi_checked(point_b, "capsule point B").is_err()
    {
        return FfiBool::FALSE;
    }
    let radius = match require_positive(radius, "capsule radius") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec3_from_ffi_checked(direction, "capsulecast direction") {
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

    let (center, half_height, rotation) = capsule_pose(point_a, point_b);
    let shape = QueryShape3D::Capsule {
        half_height,
        radius,
    };
    let result = super::with_world(|world| {
        let query = match physics_query_filter(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        world
            .get_resource::<PhysicsWorld3D>()?
            .shapecast_query(&shape, center, rotation, direction, max_dist, query)
    });

    if let Some(Some(hit)) = result {
        out_hit.write(hit.into());
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}
