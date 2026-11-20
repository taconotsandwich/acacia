//! FFI for `Camera2D`.
//!
//! Core cannot name `acacia_render2d::Camera2D` without a dependency cycle, so
//! the domain FFI crate installs typed adapters at plugin build time: one pair
//! reads and writes the registered "Camera2D" component, the others project
//! between screen and world space. This keeps the public C ABI stable without
//! adding an `acacia-render2d` dependency to core.

use std::sync::OnceLock;

use acacia_core::Entity;
use acacia_ecs::World;

use crate::abi::{ArgError, In, Out, required};
use crate::error_buffer::{report, set_last_error};
use crate::ffi::access;
use crate::ffi::batch::write_result;
use crate::script_commands::PendingCamera2D;
use crate::status::StatusCode;
use crate::types::{FfiCamera2D, FfiEntity};

#[path = "camera_2d/layout.rs"]
mod layout;
use layout::{camera2d_type_id, ffi_from_pending, pending_from_ffi, validate_camera_2d};

#[path = "camera_2d/projection.rs"]
mod projection;
pub use projection::{
    CameraFitZoomFn2D, CameraProjectionError2D, CameraProjectionFn2D, acacia_camera2d_fit_zoom,
    acacia_camera2d_screen_to_world, acacia_camera2d_world_to_screen,
    install_camera2d_fit_zoom_adapter, install_camera2d_projection_adapters,
};

/// Read the entity's `Camera2D` component, or `None` when it has none.
pub type Camera2DReadFn = fn(&World, Entity) -> Option<FfiCamera2D>;

/// Overwrite the entity's `Camera2D` component in place. Returns `false`
/// when the entity has none; the write never inserts the component.
pub type Camera2DWriteFn = fn(&World, Entity, FfiCamera2D) -> bool;

static CAMERA2D_READ: OnceLock<Camera2DReadFn> = OnceLock::new();
static CAMERA2D_WRITE: OnceLock<Camera2DWriteFn> = OnceLock::new();

pub fn install_camera2d_access_adapter(read: Camera2DReadFn, write: Camera2DWriteFn) {
    let _ = CAMERA2D_READ.set(read);
    let _ = CAMERA2D_WRITE.set(write);
}

/// The installed `adapter`, once the "Camera2D" component is registered and
/// `entity` owns one. A missing adapter reads as an unregistered component.
fn require_camera_2d<A: Copy>(
    world: &World,
    entity: Entity,
    adapter: &OnceLock<A>,
    missing: &str,
) -> Result<A, StatusCode> {
    let (Some(tid), Some(&adapter)) = (camera2d_type_id(world), adapter.get()) else {
        set_last_error("Camera2D component not registered (add SpritePlugin)");
        return Err(StatusCode::ComponentNotFound);
    };
    if !world.has_component_by_id(entity, tid) {
        set_last_error(missing);
        return Err(StatusCode::ComponentNotFound);
    }
    Ok(adapter)
}

fn require_alive(world: &World, entity: Entity) -> Result<(), StatusCode> {
    if world.is_alive(entity) {
        Ok(())
    } else {
        set_last_error("entity is not alive");
        Err(StatusCode::EntityDead)
    }
}

fn missing_camera_2d() -> StatusCode {
    set_last_error("entity has no Camera2D");
    StatusCode::ComponentNotFound
}

/// Overwrite the entity's registered `Camera2D` component in place.
///
/// Used by the deferred `CoreCommand::SetCamera2D` flush arm, so the flush
/// writes the live component exactly as the immediate setter does. The entity
/// is assumed alive (the caller checks first). No-op if no adapter is
/// installed or the entity lacks the component, mirroring the setter's
/// component-presence requirement (`set` does not insert).
pub(crate) fn write_camera_2d(world: &mut World, entity: Entity, camera: PendingCamera2D) {
    if let Some(write) = CAMERA2D_WRITE.get() {
        write(world, entity, ffi_from_pending(camera));
    }
}

/// The entity's camera. During deferred dispatch this script's own pending
/// whole-camera write replaces the live read, so it observes its own writes
/// within the same callback. Mirrors the 3D `acacia_camera3d_get`.
fn camera_2d(entity: FfiEntity) -> Result<FfiCamera2D, StatusCode> {
    access::with_world_status(|world| {
        let e = Entity::from(entity);
        require_alive(world, e)?;
        let read = require_camera_2d(world, e, &CAMERA2D_READ, "entity has no Camera2D")?;
        let live = read(world, e).ok_or_else(missing_camera_2d)?;
        if crate::script_commands::is_deferred()
            && let Some(pending) = crate::script_commands::overlay_get_camera_2d(e)
        {
            return Ok(ffi_from_pending(pending));
        }
        Ok(live)
    })
}

/// Read the entity's Camera2D component.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_get(entity: FfiEntity, out: Out<'_, FfiCamera2D>) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(out, camera_2d(entity))
}

/// Write the entity's Camera2D component.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_set(entity: FfiEntity, data: In<'_, FfiCamera2D>) -> StatusCode {
    match required(data) {
        Ok(&camera) => set_camera_2d(entity, camera),
        Err(err) => report("data", err),
    }
}

fn set_camera_2d(entity: FfiEntity, camera: FfiCamera2D) -> StatusCode {
    if let Err(status) = validate_camera_2d(&camera) {
        return status;
    }
    let deferred = crate::script_commands::is_deferred();
    let result = access::with_world_status(|world| {
        let e = Entity::from(entity);
        require_alive(world, e)?;
        let write = require_camera_2d(
            world,
            e,
            &CAMERA2D_WRITE,
            "entity has no Camera2D (set requires existing component)",
        )?;
        // Deferred dispatch records the whole-component write into this
        // script's overlay (read-your-writes) and enqueues a CoreCommand
        // applied at the phase boundary. The live component is left untouched
        // until flush so other scripts see the start-of-phase snapshot.
        // Mirrors the 3D `acacia_camera3d_set` deferral.
        if deferred {
            let pending = pending_from_ffi(camera);
            crate::script_commands::overlay_record_camera_2d(e, pending);
            access::enqueue(crate::script_commands::CoreCommand::SetCamera2D {
                entity: e,
                camera: pending,
            });
            return Ok(());
        }
        if write(world, e, camera) {
            Ok(())
        } else {
            Err(missing_camera_2d())
        }
    });
    result.err().unwrap_or(StatusCode::Ok)
}

#[cfg(test)]
#[path = "../tests/ffi/camera_2d/mod.rs"]
mod tests;
