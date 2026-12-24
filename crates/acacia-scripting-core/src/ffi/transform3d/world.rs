use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ecs::transform3d::WorldTransform3D;

use crate::ffi::transform_shared::{TransformOverlayOps, get_batch, read_global, world_transform, write_checked_out};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiQuat, FfiTransform3D, FfiVec3};
use acacia_ffi_abi::Out;

use super::Transform3dOps;

/// The world transform of `entity` as of now: the writes applied since world
/// transforms were last propagated and the running callback's pending ones
/// included. `None` when it has none.
pub fn world_transform_3d(world: &World, entity: Entity) -> Option<WorldTransform3D> {
    world_transform::<Transform3dOps>(world, entity)
}

fn global_transform_3d(entity: FfiEntity) -> Result<WorldTransform3D, StatusCode> {
    read_global::<Transform3dOps>(entity)
}

/// Copy the entity's `WorldTransform3D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform3d_get_world(entity: FfiEntity, out: Out<'_, FfiTransform3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_checked_out(out, global_transform_3d(entity).map(Transform3dOps::global_to_ffi)))
}

/// Copy a batch of entities' `WorldTransform3D` values.
///
/// Each item follows [`acacia_transform3d_get_world`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// transform unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable
/// `FfiTransform3D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform3d_get_world_batch(
    entities: *const FfiEntity,
    out: *mut FfiTransform3D,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
        unsafe {
            get_batch(entities, out, statuses, count, |entity| {
                global_transform_3d(entity).map(Transform3dOps::global_to_ffi)
            })
        }
    })
}

/// Copy the entity's world-space position (from its `WorldTransform3D`) into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform3d_get_world_position(entity: FfiEntity, out: Out<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_checked_out(out, global_transform_3d(entity).map(|gt| FfiVec3::from(gt.position()))))
}

/// Copy the entity's world-space rotation (from its `WorldTransform3D`) into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform3d_get_world_rotation(entity: FfiEntity, out: Out<'_, FfiQuat>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_checked_out(out, global_transform_3d(entity).map(|gt| FfiQuat::from(gt.rotation()))))
}

/// Copy world-space 3D positions for a batch of entities.
///
/// Each item follows [`acacia_transform3d_get_world_position`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// position unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec3`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform3d_get_world_position_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec3,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
        unsafe {
            get_batch(entities, out, statuses, count, |entity| {
                global_transform_3d(entity).map(|gt| FfiVec3::from(gt.position()))
            })
        }
    })
}

/// Copy world-space 3D rotations for a batch of entities.
///
/// Each item follows [`acacia_transform3d_get_world_rotation`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// rotation unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiQuat`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform3d_get_world_rotation_batch(
    entities: *const FfiEntity,
    out: *mut FfiQuat,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
        unsafe {
            get_batch(entities, out, statuses, count, |entity| {
                global_transform_3d(entity).map(|gt| FfiQuat::from(gt.rotation()))
            })
        }
    })
}
