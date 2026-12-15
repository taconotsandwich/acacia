use acacia_cloth::{ClothCapsuleCollider, ClothSphereCollider};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::common::{require_finite_vec3, require_positive, with_cloth_and_collider_mut, with_cloth_mut};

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
    acacia_scripting_core::abi::guard(|| {
        if !require_finite_vec3("capsule start", start_x, start_y, start_z) {
            return StatusCode::InvalidArgument;
        }
        if !require_finite_vec3("capsule end", end_x, end_y, end_z) {
            return StatusCode::InvalidArgument;
        }
        if !require_positive("capsule radius", radius) {
            return StatusCode::InvalidArgument;
        }
        with_cloth_and_collider_mut(entity, collider, |cloth, collider| {
            cloth.capsule_colliders.push(ClothCapsuleCollider {
                entity: collider,
                start: glam::Vec3::new(start_x, start_y, start_z),
                end: glam::Vec3::new(end_x, end_y, end_z),
                radius,
            });
            StatusCode::Ok
        })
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
    acacia_scripting_core::abi::guard(|| {
        if !require_finite_vec3("sphere center", x, y, z) {
            return StatusCode::InvalidArgument;
        }
        if !require_positive("sphere radius", radius) {
            return StatusCode::InvalidArgument;
        }
        with_cloth_and_collider_mut(entity, collider, |cloth, collider| {
            cloth.sphere_colliders.push(ClothSphereCollider {
                entity: collider,
                center: glam::Vec3::new(x, y, z),
                radius,
            });
            StatusCode::Ok
        })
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
    acacia_scripting_core::abi::guard(|| {
        let collider = acacia_core::Entity::from(collider);
        with_cloth_mut(entity, |cloth| {
            cloth.capsule_colliders.retain(|capsule| capsule.entity != collider);
            cloth.sphere_colliders.retain(|sphere| sphere.entity != collider);
            StatusCode::Ok
        })
    })
}

/// Stop skinning the cloth against anything at all.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_clear_colliders(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_cloth_mut(entity, |cloth| {
            cloth.capsule_colliders.clear();
            cloth.sphere_colliders.clear();
            StatusCode::Ok
        })
    })
}
