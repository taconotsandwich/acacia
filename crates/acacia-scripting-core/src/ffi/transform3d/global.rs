use acacia_ecs::transform3d::GlobalTransform3D;

use crate::abi::Out;
use crate::ffi::transform_shared::{TransformOverlayOps, get_batch, read_global, write_checked_out};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiQuat, FfiTransform3D, FfiVec3};

use super::Transform3dOps;

fn global_transform_3d(entity: FfiEntity) -> Result<GlobalTransform3D, StatusCode> {
    read_global::<Transform3dOps>(entity)
}

/// Copy the entity's `GlobalTransform3D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_global_transform_3d(entity: FfiEntity, out: Out<'_, FfiTransform3D>) -> StatusCode {
    write_checked_out(out, global_transform_3d(entity).map(Transform3dOps::global_to_ffi))
}

/// Copy a batch of entities' `GlobalTransform3D` values.
///
/// Each item follows [`acacia_entity_get_global_transform_3d`] semantics,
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
pub unsafe extern "C" fn acacia_entity_get_global_transform_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiTransform3D,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
    unsafe {
        get_batch(entities, out, statuses, count, |entity| {
            global_transform_3d(entity).map(Transform3dOps::global_to_ffi)
        })
    }
}

/// Copy the entity's world-space position (from its `GlobalTransform3D`) into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_global_position_3d(entity: FfiEntity, out: Out<'_, FfiVec3>) -> StatusCode {
    write_checked_out(out, global_transform_3d(entity).map(|gt| FfiVec3::from(gt.position)))
}

/// Copy the entity's world-space rotation (from its `GlobalTransform3D`) into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_global_rotation_3d(entity: FfiEntity, out: Out<'_, FfiQuat>) -> StatusCode {
    write_checked_out(out, global_transform_3d(entity).map(|gt| FfiQuat::from(gt.rotation)))
}

/// Copy world-space 3D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_get_global_position_3d`] semantics,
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
pub unsafe extern "C" fn acacia_entity_get_global_position_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec3,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
    unsafe {
        get_batch(entities, out, statuses, count, |entity| {
            global_transform_3d(entity).map(|gt| FfiVec3::from(gt.position))
        })
    }
}

/// Copy world-space 3D rotations for a batch of entities.
///
/// Each item follows [`acacia_entity_get_global_rotation_3d`] semantics,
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
pub unsafe extern "C" fn acacia_entity_get_global_rotation_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiQuat,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
    unsafe {
        get_batch(entities, out, statuses, count, |entity| {
            global_transform_3d(entity).map(|gt| FfiQuat::from(gt.rotation))
        })
    }
}
