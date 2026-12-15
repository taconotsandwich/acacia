use acacia_physics3d::PhysicsWorld3D;
use acacia_physics3d::queries::QueryShape3D;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::ffi::validation::{
    invalid_arg, require_finite_vec3, require_non_negative, require_non_zero_quat, require_positive,
    require_positive_vec3,
};
use acacia_scripting_core::{FfiQuat, FfiVec3, StatusCode, report};
use glam::{Quat, Vec3};

use crate::ffi_types::{FfiPhysicsQueryFfi, FfiQueryShape3DFfi};

use super::{physics_query_filter, validate_query};

pub(super) fn query_shape_from_ffi(shape: FfiQueryShape3DFfi) -> Result<QueryShape3D, StatusCode> {
    match shape.kind {
        0 => {
            let radius = require_positive(shape.a, "depenetration sphere radius")?;
            Ok(QueryShape3D::Sphere { radius })
        }
        1 => {
            let half_extents =
                require_positive_vec3(Vec3::new(shape.a, shape.b, shape.c), "depenetration box half extents")?;
            Ok(QueryShape3D::Box { half_extents })
        }
        2 => {
            let half_height = require_non_negative(shape.a, "depenetration capsule half height")?;
            let radius = require_positive(shape.b, "depenetration capsule radius")?;
            Ok(QueryShape3D::Capsule { half_height, radius })
        }
        _ => invalid_arg("invalid QueryShape3D kind"),
    }
}

/// Compute the minimal translation pushing a 3D query shape out of overlapping
/// colliders.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_depenetration(
    shape: FfiQueryShape3DFfi,
    origin: FfiVec3,
    rotation: FfiQuat,
    skin_width: f32,
    query: FfiPhysicsQueryFfi,
    out_push: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_push.is_null() {
            return report("out_push", ArgError::Null { len: None });
        }

        let shape = match query_shape_from_ffi(shape) {
            Ok(value) => value,
            Err(status) => return status,
        };
        let origin = match require_finite_vec3(Vec3::from(origin), "depenetration origin") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let rotation = match require_non_zero_quat(Quat::from(rotation), "depenetration rotation") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let skin_width = match require_non_negative(skin_width, "depenetration skin width") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if let Err(status) = validate_query(query) {
            return status;
        }

        let result = super::with_world(|world| {
            let filter = match physics_query_filter(world, query) {
                Ok(value) => value,
                Err(_) => return None,
            };
            world
                .get_resource::<PhysicsWorld3D>()
                .map(|pw| pw.depenetration(&shape, origin, rotation, skin_width, filter))
        });

        match result {
            Some(Some(push)) => {
                out_push.write(push.into());
                StatusCode::Ok
            }
            _ => StatusCode::InternalError,
        }
    })
}
