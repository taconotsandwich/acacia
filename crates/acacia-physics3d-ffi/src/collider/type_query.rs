use acacia_physics3d::Collider3D;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::helpers::pending_collider_kind;
use super::types::{
    COLLIDER_TYPE_BOX, COLLIDER_TYPE_CAPSULE, COLLIDER_TYPE_CONE, COLLIDER_TYPE_CONVEX_HULL, COLLIDER_TYPE_CYLINDER,
    COLLIDER_TYPE_HEIGHTFIELD, COLLIDER_TYPE_MESH, COLLIDER_TYPE_SPHERE,
};

/// Write the discriminant of the entity's `Collider3D` enum variant to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collider3d_get_type(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(kind) = pending_collider_kind(e) {
                out.write(kind);
                return StatusCode::Ok;
            }
            match world.get_component::<Collider3D>(e).as_deref() {
                Some(collider) => {
                    let disc = match collider {
                        Collider3D::Sphere { .. } => COLLIDER_TYPE_SPHERE,
                        Collider3D::Box { .. } => COLLIDER_TYPE_BOX,
                        Collider3D::Capsule { .. } => COLLIDER_TYPE_CAPSULE,
                        Collider3D::Cylinder { .. } => COLLIDER_TYPE_CYLINDER,
                        Collider3D::Cone { .. } => COLLIDER_TYPE_CONE,
                        Collider3D::ConvexHull { .. } => COLLIDER_TYPE_CONVEX_HULL,
                        Collider3D::Mesh { .. } => COLLIDER_TYPE_MESH,
                        Collider3D::Heightfield { .. } => COLLIDER_TYPE_HEIGHTFIELD,
                    };
                    out.write(disc);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("entity has no Collider");
                    StatusCode::ComponentNotFound
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
