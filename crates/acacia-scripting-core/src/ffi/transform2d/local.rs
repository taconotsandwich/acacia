use acacia_core::Entity;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::transform2d::Transform2D;
use acacia_script_fields::node_guard::DIMENSION_2D;

use crate::error_buffer::{report, set_last_error};
use crate::ffi::transform_shared::{
    TransformOverlayOps, get_batch, patch_local, read_local, set_batch, write_checked_out, write_transform,
};
use crate::ffi::{access, world_ptr::with_world, world_ptr::with_world_mut};
use crate::script_commands::{self, CoreCommand, teleport_status};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform2D, FfiVec2};
use acacia_ffi_abi::{In, Out, required};

use super::{Transform2dOps, ffi_vec2, vec2_from_ffi};

fn local_transform_2d(entity: FfiEntity) -> Result<Transform2D, StatusCode> {
    read_local::<Transform2dOps>(entity)
}

fn local_position_2d(entity: FfiEntity) -> Result<FfiVec2, StatusCode> {
    local_transform_2d(entity).map(|lt| ffi_vec2(lt.local_position().to_glam()))
}

fn local_rotation_2d(entity: FfiEntity) -> Result<f32, StatusCode> {
    local_transform_2d(entity).map(|lt| lt.local_rotation())
}

/// Copy the entity's `Transform2D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform2d_get(entity: FfiEntity, out: Out<'_, FfiTransform2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        tracing::trace!("acacia_transform2d_get called entity={:?}", entity);
        write_checked_out(out, local_transform_2d(entity).map(Transform2dOps::local_to_ffi))
    })
}

/// Overwrite the entity's `Transform2D`. Adds the component if absent.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform2d_set(entity: FfiEntity, transform: In<'_, FfiTransform2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        tracing::trace!("acacia_transform2d_set called entity={:?}", entity);
        match required(transform) {
            Ok(&transform) => set_transform_2d(entity, transform),
            Err(err) => report("transform", err),
        }
    })
}

fn set_transform_2d(entity: FfiEntity, ffi_t: FfiTransform2D) -> StatusCode {
    write_transform::<Transform2dOps>(entity, ffi_t)
}

/// Set the entity's local 2D pose without its jump contributing object motion
/// or physics interpolation.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform2d_teleport(entity: FfiEntity, transform: In<'_, FfiTransform2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| match required(transform) {
        Ok(&transform) => teleport_transform_2d(entity, transform),
        Err(err) => report("transform", err),
    })
}

fn teleport_transform_2d(entity: FfiEntity, transform: FfiTransform2D) -> StatusCode {
    let entity = Entity::from(entity);
    match with_world(|world| world.validate_transform_motion_write(entity)) {
        Some(Ok(())) => {}
        Some(Err(error)) => return teleport_status(Err(error)),
        None => return access::no_world_status(),
    }
    if let Some(status) = access::guard_transform_insert(entity, DIMENSION_2D) {
        return status;
    }
    let local = Transform2dOps::local_from_ffi(transform);
    if script_commands::is_deferred() {
        script_commands::overlay_record_transform_2d(entity, transform);
        access::enqueue(CoreCommand::TeleportTransform2D {
            entity,
            transform: local,
        });
        return StatusCode::Ok;
    }
    with_world_mut(|world| teleport_status(world.teleport_transform_2d(entity, local))).unwrap_or_else(|| {
        set_last_error("no exclusive world access");
        StatusCode::InternalError
    })
}

/// Overwrite a batch of entities' `Transform2D` components.
///
/// Each item follows [`acacia_transform2d_set`] semantics, including
/// deferred read-through overlay recording and node-dimension guards. When
/// `statuses` is non-null, it receives one status per item. The return value is
/// `Ok` only when every item succeeds; otherwise it is the first failing item
/// status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `transforms` must point to `count` readable
/// `FfiTransform2D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform2d_set_batch(
    entities: *const FfiEntity,
    transforms: *const FfiTransform2D,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `transforms`, and `statuses` address `count` items.
        unsafe { set_batch(entities, transforms, statuses, count, "transforms", set_transform_2d) }
    })
}

/// Read the position component of the entity's `Transform2D`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform2d_get_position(entity: FfiEntity, out: Out<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_checked_out(out, local_position_2d(entity)))
}

/// Write the position component of the entity's `Transform2D`. The entity
/// must already have a `Transform2D` component.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform2d_set_position(entity: FfiEntity, position: In<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| match required(position) {
        Ok(&position) => set_position_2d(entity, position),
        Err(err) => report("position", err),
    })
}

fn set_position_2d(entity: FfiEntity, position: FfiVec2) -> StatusCode {
    let pos = vec2_from_ffi(position);
    patch_local::<Transform2dOps>(
        entity,
        |e| script_commands::overlay_record_position_2d(e, pos),
        |e| CoreCommand::SetPosition2D {
            entity: e,
            position: [pos.x, pos.y],
        },
        |lt| lt.set_local_position(pos.to_script()),
    )
}

/// Read local 2D positions for a batch of entities.
///
/// Each item follows [`acacia_transform2d_get_position`] semantics. When
/// `statuses` is non-null, it receives one status per item. Failed items leave
/// the corresponding output position unchanged. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec2`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform2d_get_position_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec2,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
        unsafe { get_batch(entities, out, statuses, count, local_position_2d) }
    })
}

/// Write local 2D positions for a batch of entities.
///
/// Each item follows [`acacia_transform2d_set_position`] semantics, including
/// deferred read-through overlay recording. When `statuses` is non-null, it
/// receives one status per item. The return value is `Ok` only when every item
/// succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `positions` must point to `count` readable `FfiVec2`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform2d_set_position_batch(
    entities: *const FfiEntity,
    positions: *const FfiVec2,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `positions`, and `statuses` address `count` items.
        unsafe { set_batch(entities, positions, statuses, count, "positions", set_position_2d) }
    })
}

/// Read the entity's local 2D rotation (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform2d_get_rotation(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_checked_out(out, local_rotation_2d(entity)))
}

/// Write the entity's local 2D rotation (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform2d_set_rotation(entity: FfiEntity, rotation: In<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| match required(rotation) {
        Ok(&rotation) => set_rotation_2d(entity, rotation),
        Err(err) => report("rotation", err),
    })
}

fn set_rotation_2d(entity: FfiEntity, new_rot: f32) -> StatusCode {
    patch_local::<Transform2dOps>(
        entity,
        |e| script_commands::overlay_record_rotation_2d(e, new_rot),
        |e| CoreCommand::SetRotation2D {
            entity: e,
            rotation: new_rot,
        },
        |lt| lt.set_local_rotation(new_rot),
    )
}

/// Read local 2D rotations for a batch of entities.
///
/// Each item follows [`acacia_transform2d_get_rotation`] semantics. When
/// `statuses` is non-null, it receives one status per item. Failed items leave
/// the corresponding output rotation unchanged. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `f32` values.
/// `statuses`, when non-null, must point to `count` writable `StatusCode`
/// values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform2d_get_rotation_batch(
    entities: *const FfiEntity,
    out: *mut f32,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
        unsafe { get_batch(entities, out, statuses, count, local_rotation_2d) }
    })
}

/// Write local 2D rotations for a batch of entities.
///
/// Each item follows [`acacia_transform2d_set_rotation`] semantics, including
/// deferred read-through overlay recording. When `statuses` is non-null, it
/// receives one status per item. The return value is `Ok` only when every item
/// succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `rotations` must point to `count` readable `f32`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform2d_set_rotation_batch(
    entities: *const FfiEntity,
    rotations: *const f32,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `rotations`, and `statuses` address `count` items.
        unsafe { set_batch(entities, rotations, statuses, count, "rotations", set_rotation_2d) }
    })
}
