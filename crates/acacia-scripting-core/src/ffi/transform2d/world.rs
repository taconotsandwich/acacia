use acacia_core::Entity;
use acacia_core::engine::ToGlam;
use acacia_ecs::World;
use acacia_ecs::transform2d::WorldTransform2D;

use crate::ffi::transform_shared::{TransformOverlayOps, get_batch, read_global, world_transform, write_checked_out};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform2D, FfiVec2};
use acacia_ffi_abi::Out;

use super::{Transform2dOps, ffi_vec2};

/// The world transform of `entity` as of now: the writes applied since world
/// transforms were last propagated and the running callback's pending ones
/// included. `None` when it has none.
pub fn world_transform_2d(world: &World, entity: Entity) -> Option<WorldTransform2D> {
    world_transform::<Transform2dOps>(world, entity)
}

fn global_transform_2d(entity: FfiEntity) -> Result<WorldTransform2D, StatusCode> {
    read_global::<Transform2dOps>(entity)
}

fn global_position_2d(entity: FfiEntity) -> Result<FfiVec2, StatusCode> {
    global_transform_2d(entity).map(|gt| ffi_vec2(gt.position().to_glam()))
}

fn global_rotation_2d(entity: FfiEntity) -> Result<f32, StatusCode> {
    global_transform_2d(entity).map(|gt| gt.rotation())
}

/// Read the entity's computed world-space 2D transform.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform2d_get_world(entity: FfiEntity, out: Out<'_, FfiTransform2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_checked_out(out, global_transform_2d(entity).map(Transform2dOps::global_to_ffi)))
}

/// Copy a batch of entities' `WorldTransform2D` values.
///
/// Each item follows [`acacia_transform2d_get_world`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// transform unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable
/// `FfiTransform2D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform2d_get_world_batch(
    entities: *const FfiEntity,
    out: *mut FfiTransform2D,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
        unsafe {
            get_batch(entities, out, statuses, count, |entity| {
                global_transform_2d(entity).map(Transform2dOps::global_to_ffi)
            })
        }
    })
}

/// Read the entity's world-space 2D position.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform2d_get_world_position(entity: FfiEntity, out: Out<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_checked_out(out, global_position_2d(entity)))
}

/// Read the entity's world-space 2D rotation (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform2d_get_world_rotation(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_checked_out(out, global_rotation_2d(entity)))
}

/// Read world-space 2D positions for a batch of entities.
///
/// Each item follows [`acacia_transform2d_get_world_position`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// position unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec2`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform2d_get_world_position_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec2,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
        unsafe { get_batch(entities, out, statuses, count, global_position_2d) }
    })
}

/// Read world-space 2D rotations for a batch of entities.
///
/// Each item follows [`acacia_transform2d_get_world_rotation`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// rotation unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `f32` values.
/// `statuses`, when non-null, must point to `count` writable `StatusCode`
/// values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform2d_get_world_rotation_batch(
    entities: *const FfiEntity,
    out: *mut f32,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
        unsafe { get_batch(entities, out, statuses, count, global_rotation_2d) }
    })
}
