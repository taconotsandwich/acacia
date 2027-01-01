use acacia_core::engine::ToScript;
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_physics3d::engine::resolve_query_filter_3d;
use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
use acacia_physics3d::{PhysicsHit3D, PhysicsLayerMask, PhysicsSettings3D};
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::validation::{invalid_arg, require_finite_vec3};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, checked_write, report};
use glam::Vec3;

use crate::ffi_types::{FfiPhysicsQueryFfi, FfiRaycastHitFfi};

const SETTINGS_OVERLAY_KEY: &str = "acacia.physics3d.settings";
const MISSING_SETTINGS: &str = "PhysicsSettings3D resource not found";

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
    let layers = if query.layer_mask == u32::MAX {
        None
    } else {
        Some(PhysicsLayerMask::new(query.layer_mask))
    };
    let filter = PhysicsQueryFilter3D {
        layers,
        trigger_mode: trigger_mode_from_ffi(query.trigger_mode)?,
        hit_backfaces: query.hit_backfaces != 0,
        ignore: (query.has_ignore != 0).then(|| FfiEntity(query.ignore_entity).into()),
    };
    let settings = world.get_resource::<PhysicsSettings3D>();
    Ok(resolve_query_filter_3d(filter, settings.as_deref()))
}

impl From<PhysicsHit3D> for FfiRaycastHitFfi {
    fn from(hit: PhysicsHit3D) -> Self {
        Self {
            point: hit.point.to_script(),
            normal: hit.normal.to_script(),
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

        checked_write::read_resource_with(
            SETTINGS_OVERLAY_KEY,
            MISSING_SETTINGS,
            |settings: &PhysicsSettings3D| {
                out_gravity.write(settings.gravity.into());
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Set the current physics gravity vector.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_set_gravity(gravity: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let gravity = match required(gravity) {
            Ok(gravity) => require_finite_vec3(Vec3::from(*gravity), "gravity"),
            Err(err) => return report("gravity", err),
        };
        let gravity = match gravity {
            Ok(gravity) => gravity,
            Err(status) => return status,
        };
        checked_write::write_resource(
            SETTINGS_OVERLAY_KEY,
            MISSING_SETTINGS,
            |_: &PhysicsSettings3D| Ok::<_, &str>(gravity),
            |settings, gravity| settings.gravity = gravity,
        )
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
