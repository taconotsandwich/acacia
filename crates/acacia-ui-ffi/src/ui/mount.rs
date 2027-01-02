use super::*;
use acacia_core::engine::EntityBits;
// ---------------------------------------------------------------------------
// UICanvasMount: a canvas drawn inside another canvas at one of its elements
// ---------------------------------------------------------------------------

/// The mount of a canvas drawn on its own window.
const UNMOUNTED: FfiUICanvasMount = FfiUICanvasMount { host: 0, element: 0 };

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_canvas_mount_get(entity: FfiEntity, out_data: Out<'_, FfiUICanvasMount>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_data.is_null() {
            return report("out_data", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if let Err(status) = require_canvas(world, e) {
                return status;
            }
            let mount = world
                .get_component::<acacia_ui_mount::UICanvasMount>(e)
                .map_or(UNMOUNTED, |mount| FfiUICanvasMount {
                    host: FfiEntity::from(mount.host()).0,
                    element: acacia_events::entity_to_u64(mount.element()),
                });
            out_data.write(mount);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Mount the canvas on `entity` at an element of the canvas `host`, or with a
/// `host` of 0 draw it on its own window again. A host that is not a live
/// canvas, a mount that names no element, and a host that is the canvas or is
/// drawn inside it are refused with `InvalidArgument`, leaving the canvas as it
/// was.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_canvas_mount_set(entity: FfiEntity, data: In<'_, FfiUICanvasMount>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if let Err(status) = require_canvas(world, e) {
                return status;
            }
            let ffi = data;
            let mount = bits_to_optional_entity(ffi.host).map(|host| {
                acacia_ui_mount::UICanvasMount::new(
                    host,
                    bits_to_optional_entity(ffi.element).unwrap_or(acacia_core::Entity::PLACEHOLDER),
                )
            });
            match acacia_ui_mount::set_canvas_mount(world, e, mount) {
                Ok(()) => StatusCode::Ok,
                Err(refusal) => {
                    set_last_error(&refusal.to_string());
                    StatusCode::InvalidArgument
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
