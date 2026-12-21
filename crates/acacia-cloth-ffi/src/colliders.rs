use acacia_cloth::{ClothCapsuleCollider, ClothData, ClothSphereCollider, engine};
use acacia_core::Entity;
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::Vec3;

use super::common::{check_collider_alive, reject_error, write_cloth_infallible};

/// Skin the cloth against a capsule carried by another entity.
///
/// The shape is given in that entity's local space and is placed into the
/// world from its transform before every solver tick, so the capsule follows
/// the body it belongs to.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_add_capsule_collider(
    entity: FfiEntity,
    collider: FfiEntity,
    start_x: f32,
    start_y: f32,
    start_z: f32,
    end_x: f32,
    end_y: f32,
    end_z: f32,
    radius: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let draft = ClothCapsuleCollider {
            entity: Entity::from(collider),
            start: Vec3::new(start_x, start_y, start_z),
            end: Vec3::new(end_x, end_y, end_z),
            radius,
        };
        let validated = match engine::check_add_capsule_collider(&ClothData::default(), draft) {
            Ok(validated) => validated,
            Err(err) => return reject_error(err),
        };
        if let Err(status) = check_collider_alive(collider) {
            return status;
        }
        write_cloth_infallible(entity, validated, engine::apply_add_capsule_collider)
    })
}

/// Skin the cloth against a sphere carried by another entity, the same way
/// [`acacia_cloth_add_capsule_collider`] does for a capsule.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_add_sphere_collider(
    entity: FfiEntity,
    collider: FfiEntity,
    x: f32,
    y: f32,
    z: f32,
    radius: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let draft = ClothSphereCollider {
            entity: Entity::from(collider),
            center: Vec3::new(x, y, z),
            radius,
        };
        let validated = match engine::check_add_sphere_collider(&ClothData::default(), draft) {
            Ok(validated) => validated,
            Err(err) => return reject_error(err),
        };
        if let Err(status) = check_collider_alive(collider) {
            return status;
        }
        write_cloth_infallible(entity, validated, engine::apply_add_sphere_collider)
    })
}

/// Stop skinning the cloth against every shape referencing `collider`.
///
/// Keyed on the entity rather than on a per-shape handle because that is what
/// a caller has: the reference is the identity of a cloth collider, so a body
/// that leaves is removed by naming it once. A reference whose entity has
/// already been despawned is removable too -- refusing to let a script tidy up
/// after a despawn would leave the list growing with nothing to show for it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_remove_collider(entity: FfiEntity, collider: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| write_cloth_infallible(entity, Entity::from(collider), engine::apply_remove_collider))
}

/// Stop skinning the cloth against anything at all.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_clear_colliders(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| write_cloth_infallible(entity, (), |cloth, ()| engine::apply_clear_colliders(cloth)))
}
