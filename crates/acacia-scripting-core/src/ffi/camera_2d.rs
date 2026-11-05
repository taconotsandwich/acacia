//! FFI for `Camera2D`.
//!
//! The component get/set bridge lives in `acacia-scripting-core` because core
//! can operate through layout-compatible reads/writes against the registered
//! "Camera2D" component. Screen/world projection needs `acacia-render2d`
//! resources, so the domain FFI crate installs projection adapters at plugin
//! build time. This keeps the public C ABI stable without adding an
//! `acacia-render2d` dependency cycle to core.

use crate::error_buffer::set_last_error;
use crate::ffi::world_ptr::with_world;
use crate::script_commands::PendingCamera2D;
use crate::status::StatusCode;
use crate::types::{FfiCamera2D, FfiEntity};

#[path = "camera_2d/layout.rs"]
mod layout;
use layout::{
    CameraLayout2D, camera2d_type_id, ffi_from_layout, ffi_from_pending, layout_from_ffi,
    pending_from_ffi, validate_camera_2d,
};

#[path = "camera_2d/projection.rs"]
mod projection;
pub use projection::{
    CameraFitZoomFn2D, CameraProjectionError2D, CameraProjectionFn2D, acacia_camera2d_fit_zoom,
    acacia_camera2d_screen_to_world, acacia_camera2d_world_to_screen,
    install_camera2d_fit_zoom_adapter, install_camera2d_projection_adapters,
};

/// Overwrite the entity's registered `Camera2D` component in place.
///
/// Shared by the immediate (editor) setter path and the deferred
/// `CoreCommand::SetCamera2D` flush arm so both write the live component
/// identically. The entity is assumed alive (the caller checks first). No-op if
/// `Camera2D` is not registered or the entity lacks it, mirroring the setter's
/// component-presence requirement (`set` does not insert).
pub(crate) fn write_camera_2d(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    camera: PendingCamera2D,
) {
    let layout = layout_from_ffi(ffi_from_pending(camera));
    let Some(tid) = camera2d_type_id(world) else {
        return;
    };
    let Some(ptr) = world.component_ptr_mut_by_id(entity, tid) else {
        return;
    };
    // Safety: CameraLayout2D's layout matches the registered Camera2D component
    // (verified by `bindings/output/layout_assertions.rs`).
    unsafe { *(ptr as *mut CameraLayout2D) = layout };
}

/// Read the entity's Camera2D component.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCamera2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera2d_get(
    entity: FfiEntity,
    out: *mut FfiCamera2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(tid) = camera2d_type_id(world) else {
            set_last_error("Camera2D component not registered (add SpritePlugin)");
            return StatusCode::ComponentNotFound;
        };
        if !world.has_component_by_id(e, tid) {
            set_last_error("entity has no Camera2D");
            return StatusCode::ComponentNotFound;
        }
        let Some(ptr) = world.get_component_ptr_by_id(e, tid) else {
            set_last_error("entity has no Camera2D");
            return StatusCode::ComponentNotFound;
        };
        // Safety: CameraLayout2D's layout matches the registered Camera2D
        // component (verified by `bindings/output/layout_assertions.rs`).
        let layout = unsafe { *(ptr as *const CameraLayout2D) };
        // Read-through overlay: during deferred dispatch, return this script's
        // own pending whole-camera write so it observes its own writes within
        // the same callback. The setter records a whole-component write, so the
        // overlay (when present) fully replaces the live read. Mirrors the 3D
        // `acacia_camera3d_get`.
        let ffi_cam = if crate::script_commands::is_deferred() {
            crate::script_commands::overlay_get_camera_2d(e)
                .map(ffi_from_pending)
                .unwrap_or_else(|| ffi_from_layout(layout))
        } else {
            ffi_from_layout(layout)
        };
        unsafe { *out = ffi_cam };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the entity's Camera2D component.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiCamera2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera2d_set(
    entity: FfiEntity,
    data: *const FfiCamera2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi_cam = unsafe { *data };
    if let Err(status) = validate_camera_2d(&ffi_cam) {
        return status;
    }
    let layout = layout_from_ffi(ffi_cam);

    // Deferred dispatch: validate against the live world, record the whole-
    // component write into this script's overlay (read-your-writes), and enqueue
    // a CoreCommand applied at the phase boundary. The live component is left
    // untouched until flush so other scripts see the start-of-phase snapshot.
    // Mirrors the 3D `acacia_camera3d_set` deferral.
    if crate::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(tid) = camera2d_type_id(world) else {
                set_last_error("Camera2D component not registered (add SpritePlugin)");
                return StatusCode::ComponentNotFound;
            };
            if !world.has_component_by_id(e, tid) {
                set_last_error("entity has no Camera2D (set requires existing component)");
                return StatusCode::ComponentNotFound;
            }
            let pending = pending_from_ffi(ffi_cam);
            crate::script_commands::overlay_record_camera_2d(e, pending);
            crate::ffi::access::enqueue(crate::script_commands::CoreCommand::SetCamera2D {
                entity: e,
                camera: pending,
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(tid) = camera2d_type_id(world) else {
            set_last_error("Camera2D component not registered (add SpritePlugin)");
            return StatusCode::ComponentNotFound;
        };
        if !world.has_component_by_id(e, tid) {
            set_last_error("entity has no Camera2D (set requires existing component)");
            return StatusCode::ComponentNotFound;
        }
        let written = acacia_ecs::WorldAccess::from_shared(world).with_component_mut_by_id(
            e,
            tid,
            |mut slot| {
                let ptr = slot.as_mut_ptr();
                // Safety: CameraLayout2D's layout matches the registered Camera2D
                // component (verified by `bindings/output/layout_assertions.rs`),
                // and `ptr` is backed by the column guard `slot` holds for this
                // closure.
                unsafe { *(ptr as *mut CameraLayout2D) = layout };
            },
        );
        if written.is_none() {
            set_last_error("entity has no Camera2D");
            return StatusCode::ComponentNotFound;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
#[path = "../tests/ffi/camera_2d/mod.rs"]
mod tests;
