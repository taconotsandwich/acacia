use acacia_core::Entity;
use acacia_ecs::transform3d::Transform3D;
use acacia_script_fields::node_guard::DIMENSION_3D;

use crate::error_buffer::{report, set_last_error};
use crate::ffi::transform_shared::{
    TransformOverlayOps, get_batch, patch_local, read_local, set_batch, write_checked_out, write_transform,
};
use crate::ffi::{access, world_ptr::with_world, world_ptr::with_world_mut};
use crate::script_commands::{self, CoreCommand};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform3D, FfiVec3};
use acacia_ffi_abi::{In, Out, required};

use super::Transform3dOps;
use crate::script_commands::teleport_status;

fn local_transform_3d(entity: FfiEntity) -> Result<Transform3D, StatusCode> {
    read_local::<Transform3dOps>(entity)
}

/// Copy the entity's `Transform3D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform3d_get(entity: FfiEntity, out: Out<'_, FfiTransform3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        tracing::trace!("acacia_transform3d_get called entity={:?}", entity);
        write_checked_out(out, local_transform_3d(entity).map(Transform3dOps::local_to_ffi))
    })
}

/// Overwrite the entity's `Transform3D` with the value at `transform`.
/// If the entity does not have a `Transform3D`, one is added.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform3d_set(entity: FfiEntity, transform: In<'_, FfiTransform3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        tracing::trace!("acacia_transform3d_set called entity={:?}", entity);
        match required(transform) {
            Ok(&transform) => set_transform_3d(entity, transform),
            Err(err) => report("transform", err),
        }
    })
}

fn set_transform_3d(entity: FfiEntity, ffi_t: FfiTransform3D) -> StatusCode {
    write_transform::<Transform3dOps>(entity, ffi_t)
}

/// Set the entity's local pose without its jump contributing object motion.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform3d_teleport(entity: FfiEntity, transform: In<'_, FfiTransform3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| match required(transform) {
        Ok(&transform) => teleport_transform_3d(entity, transform),
        Err(err) => report("transform", err),
    })
}

fn teleport_transform_3d(entity: FfiEntity, transform: FfiTransform3D) -> StatusCode {
    let entity = Entity::from(entity);
    // Refusal must precede overlay/enqueue, not merely the eventual flush.
    match with_world(|world| world.validate_transform_motion_write(entity)) {
        Some(Ok(())) => {}
        Some(Err(error)) => return teleport_status(Err(error)),
        None => return access::no_world_status(),
    }
    if let Some(status) = access::guard_transform_insert(entity, DIMENSION_3D) {
        return status;
    }
    if script_commands::is_deferred() {
        script_commands::overlay_record_transform(entity, transform);
        access::enqueue(CoreCommand::TeleportTransform {
            entity,
            transform: transform.into(),
        });
        return StatusCode::Ok;
    }
    with_world_mut(|world| teleport_status(world.teleport_transform_3d(entity, transform.into()))).unwrap_or_else(
        || {
            set_last_error("no exclusive world access");
            StatusCode::InternalError
        },
    )
}

/// Overwrite a batch of entities' `Transform3D` components.
///
/// Each item follows [`acacia_transform3d_set`] semantics, including
/// deferred read-through overlay recording and node-dimension guards. When
/// `statuses` is non-null, it receives one status per item. The return value is
/// `Ok` only when every item succeeds; otherwise it is the first failing item
/// status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `transforms` must point to `count` readable
/// `FfiTransform3D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform3d_set_batch(
    entities: *const FfiEntity,
    transforms: *const FfiTransform3D,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `transforms`, and `statuses` address `count` items.
        unsafe { set_batch(entities, transforms, statuses, count, "transforms", set_transform_3d) }
    })
}

/// Copy the entity's position (from its `Transform3D`) into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform3d_get_position(entity: FfiEntity, out: Out<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        tracing::trace!("acacia_transform3d_get_position called entity={:?}", entity);
        write_checked_out(
            out,
            local_transform_3d(entity).map(|lt| FfiVec3::from(lt.local_position())),
        )
    })
}

/// Set only the position field of the entity's `Transform3D`.
/// The entity must already have a `Transform3D` component.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_transform3d_set_position(entity: FfiEntity, position: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        tracing::trace!("acacia_transform3d_set_position called entity={:?}", entity);
        match required(position) {
            Ok(&position) => set_position_3d(entity, position),
            Err(err) => report("position", err),
        }
    })
}

fn set_position_3d(entity: FfiEntity, pos: FfiVec3) -> StatusCode {
    patch_local::<Transform3dOps>(
        entity,
        |e| script_commands::overlay_record_position(e, glam::Vec3::new(pos.x, pos.y, pos.z)),
        |e| CoreCommand::SetPosition {
            entity: e,
            position: [pos.x, pos.y, pos.z],
        },
        |lt| lt.set_local_position(pos.into()),
    )
}

/// Copy local 3D positions for a batch of entities.
///
/// Each item follows [`acacia_transform3d_get_position`] semantics. When
/// `statuses` is non-null, it receives one status per item. Failed items leave
/// the corresponding output position unchanged. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec3`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform3d_get_position_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec3,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `out`, and `statuses` address `count` items.
        unsafe {
            get_batch(entities, out, statuses, count, |entity| {
                local_transform_3d(entity).map(|lt| FfiVec3::from(lt.local_position()))
            })
        }
    })
}

/// Set local 3D positions for a batch of entities.
///
/// Each item follows [`acacia_transform3d_set_position`] semantics, including
/// deferred read-through overlay recording. When `statuses` is non-null, it
/// receives one status per item. The return value is `Ok` only when every item
/// succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `positions` must point to `count` readable `FfiVec3`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_transform3d_set_position_batch(
    entities: *const FfiEntity,
    positions: *const FfiVec3,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `entities`, `positions`, and `statuses` address `count` items.
        unsafe { set_batch(entities, positions, statuses, count, "positions", set_position_3d) }
    })
}
