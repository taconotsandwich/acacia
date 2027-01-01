use acacia_core::{Quaternion, Vector3};
use acacia_ffi_abi::{ArgError, In, Out};
use acacia_physics3d::PhysicsWorld3D;
use acacia_scripting_core::ffi::validation::{require_finite_vec3, require_non_negative, require_non_zero_quat};
use acacia_scripting_core::{FfiQuat, FfiVec3, StatusCode, report};

use crate::collider::ShapeArgs;
use crate::ffi_types::{FfiColliderShape3D, FfiPhysicsQueryFfi};

use super::{physics_query_filter, validate_query};

/// Compute the minimal translation pushing a collider shape out of
/// overlapping colliders.
///
/// # Safety
///
/// Each shape buffer pointer comes with its count of readable values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_physics3d_depenetration(
    shape: In<'_, FfiColliderShape3D>,
    points: *const Vector3,
    point_count: i32,
    indices: *const u32,
    index_count: i32,
    heights: *const f32,
    height_count: i32,
    origin: FfiVec3,
    rotation: FfiQuat,
    skin_width: f32,
    query: FfiPhysicsQueryFfi,
    out_push: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_push.is_null() {
            return report("out_push", ArgError::Null { len: None });
        }

        // SAFETY: the caller passes each shape buffer with its count.
        let args = unsafe { ShapeArgs::read(shape, points, point_count, indices, index_count, heights, height_count) };
        let shape = match args.and_then(|args| args.to_shape()) {
            Ok(value) => value,
            Err(status) => return status,
        };
        let origin = match require_finite_vec3(Vector3::from(origin), "depenetration origin") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let rotation = match require_non_zero_quat(Quaternion::from(rotation), "depenetration rotation") {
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
