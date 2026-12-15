use acacia_ecs::World;
use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
use acacia_physics3d::{PhysicsConfig3D, PhysicsHit3D};
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::ffi::validation::{invalid_arg, require_finite_vec3};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};
use glam::{Quat, Vec3};

use crate::ffi_types::{FfiPhysicsQueryFfi, FfiRaycastHitFfi};

fn trigger_mode_from_ffi(value: u8) -> Result<QueryTriggerMode3D, StatusCode> {
    match value {
        0 => Ok(QueryTriggerMode3D::UseGlobal),
        1 => Ok(QueryTriggerMode3D::Ignore),
        2 => Ok(QueryTriggerMode3D::Collide),
        3 => Ok(QueryTriggerMode3D::Only),
        _ => invalid_arg("invalid QueryTriggerMode"),
    }
}

fn validate_query(query: FfiPhysicsQueryFfi) -> Result<(), StatusCode> {
    trigger_mode_from_ffi(query.trigger_mode).map(|_| ())
}

fn physics_query_filter(world: &World, query: FfiPhysicsQueryFfi) -> Result<PhysicsQueryFilter3D, StatusCode> {
    let queries_hit_triggers = world
        .get_resource::<PhysicsConfig3D>()
        .map(|config| config.queries_hit_triggers)
        .unwrap_or(true);

    let layers = if query.layer_mask == u32::MAX {
        None
    } else {
        Some(query.layer_mask)
    };
    Ok(PhysicsQueryFilter3D {
        layers,
        trigger_mode: trigger_mode_from_ffi(query.trigger_mode)?,
        hit_backfaces: query.hit_backfaces != 0,
        ignore: (query.has_ignore != 0).then(|| FfiEntity(query.ignore_entity).into()),
    }
    .resolve_global_triggers(queries_hit_triggers))
}

impl From<PhysicsHit3D> for FfiRaycastHitFfi {
    fn from(hit: PhysicsHit3D) -> Self {
        Self {
            point: hit.point,
            normal: hit.normal,
            distance: hit.distance,
            entity: FfiEntity::from(hit.entity).0,
        }
    }
}

fn capsule_pose(point_a: FfiVec3, point_b: FfiVec3) -> (Vec3, f32, Quat) {
    let a: Vec3 = point_a.into();
    let b: Vec3 = point_b.into();
    let axis = b - a;
    let length = axis.length();
    let rotation = if length > 1e-6 {
        Quat::from_rotation_arc(Vec3::Y, axis / length)
    } else {
        Quat::IDENTITY
    };

    ((a + b) * 0.5, length * 0.5, rotation)
}

/// Get the current physics gravity vector.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_get_gravity(out_gravity: Out<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_gravity.is_null() {
            return report("out_gravity", ArgError::Null { len: None });
        }

        match with_world(|world| world.get_resource::<PhysicsConfig3D>().map(|config| config.gravity)) {
            Some(Some(gravity)) => {
                out_gravity.write(gravity.into());
                StatusCode::Ok
            }
            _ => StatusCode::InternalError,
        }
    })
}

/// Set the current physics gravity vector.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_set_gravity(gravity: FfiVec3) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let gravity = match require_finite_vec3(Vec3::from(gravity), "gravity") {
            Ok(value) => value,
            Err(status) => return status,
        };
        match with_world_mut(|world| {
            if let Some(config) = world.get_resource_mut::<PhysicsConfig3D>() {
                config.gravity = gravity;
                StatusCode::Ok
            } else {
                StatusCode::InternalError
            }
        }) {
            Some(status) => status,
            None => StatusCode::InternalError,
        }
    })
}

mod raycast;
pub use raycast::{acacia_physics3d_raycast, acacia_physics3d_raycast_all};

mod shapecast;
pub use shapecast::{acacia_physics3d_boxcast, acacia_physics3d_capsulecast, acacia_physics3d_spherecast};

mod overlap;
pub use overlap::{
    acacia_physics3d_overlap_box, acacia_physics3d_overlap_capsule, acacia_physics3d_overlap_sphere,
    acacia_physics3d_point_inside,
};

mod depenetration;
pub use depenetration::acacia_physics3d_depenetration;
