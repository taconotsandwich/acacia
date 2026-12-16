use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
use acacia_physics3d::{PhysicsHit3D, PhysicsLayerMask, PhysicsSettings3D};
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::ffi::validation::{invalid_arg, require_finite_vec3};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};
use glam::Vec3;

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
        .get_resource::<PhysicsSettings3D>()
        .map(|config| config.queries_hit_triggers)
        .unwrap_or(true);

    let layers = if query.layer_mask == u32::MAX {
        None
    } else {
        Some(PhysicsLayerMask::new(query.layer_mask))
    };
    let trigger_mode = match trigger_mode_from_ffi(query.trigger_mode)? {
        QueryTriggerMode3D::UseGlobal => {
            if queries_hit_triggers {
                QueryTriggerMode3D::Collide
            } else {
                QueryTriggerMode3D::Ignore
            }
        }
        mode => mode,
    };
    Ok(PhysicsQueryFilter3D {
        layers,
        trigger_mode,
        hit_backfaces: query.hit_backfaces != 0,
        ignore: (query.has_ignore != 0).then(|| FfiEntity(query.ignore_entity).into()),
    })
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

/// Get the current physics gravity vector.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_get_gravity(out_gravity: Out<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_gravity.is_null() {
            return report("out_gravity", ArgError::Null { len: None });
        }

        match with_world(|world| world.get_resource::<PhysicsSettings3D>().map(|config| config.gravity)) {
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
pub extern "C" fn acacia_physics3d_set_gravity(gravity: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let gravity = match required(gravity) {
            Ok(gravity) => *gravity,
            Err(err) => return report("gravity", err),
        };
        let gravity = match require_finite_vec3(Vec3::from(gravity), "gravity") {
            Ok(value) => value,
            Err(status) => return status,
        };
        match with_world_mut(|world| {
            if let Some(config) = world.get_resource_mut::<PhysicsSettings3D>() {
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
pub use shapecast::{
    acacia_physics3d_boxcast, acacia_physics3d_capsulecast, acacia_physics3d_shapecast, acacia_physics3d_spherecast,
};

mod overlap;
pub use overlap::{
    acacia_physics3d_overlap_box, acacia_physics3d_overlap_capsule, acacia_physics3d_overlap_sphere,
    acacia_physics3d_point_inside,
};

mod depenetration;
pub use depenetration::acacia_physics3d_depenetration;
