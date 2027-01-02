use std::sync::Arc;

use acacia_core::Entity;
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use acacia_ui_api::engine::ui_listener_id;
use acacia_ui_api::event_codec::decode_ui_event;
use acacia_ui_api::{UIListenerCallback, UIListenerOptions, UIScrollAlignment};
use acacia_ui_mount::dom::ops::{
    blur_element, check_visibility, close_popup, dispatch_event, get_bounding_client_rect, resolve_canvas,
    scroll_into_view, scroll_offset, show_modal, show_popover, toggle_popover, with_action_sink,
};
use acacia_ui_mount::presentation::{try_presentation_focus, try_presentation_set_scroll_offset};
use acacia_ui_mount::{CheckVisibilityOptions, UIDocumentStore};

use super::fallback::with_dom_fallback;
use super::helpers::{
    FfiDomRect, codec_error_status, finish_bool_write, no_world_status, read_bytes_arg, read_utf8_arg, require_out,
    resolve_canvas_arg, resolve_canvas_in_world, ui_error_status, with_instance_read, with_instance_write,
};
use super::managed_listener::ManagedListener;
use super::{with_world, with_world_mut};

/// Writes 0, not an error, for an element or canvas that is gone: that element
/// is not visible.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_check_visibility(
    canvas: FfiEntity,
    element: FfiEntity,
    visibility_property: u8,
    out_visible: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_visible", &out_visible) {
            return status;
        }
        let el = Entity::from(element);
        let options = CheckVisibilityOptions::default().with_visibility_property(visibility_property != 0);
        let answer = with_world(|world| {
            let Ok(canvas) = resolve_canvas(world, resolve_canvas_arg(canvas), el) else {
                return false;
            };
            world.get_resource::<UIDocumentStore>().is_some_and(|store| {
                store
                    .get(canvas)
                    .is_some_and(|state| check_visibility(world, state, el, options))
            })
        });
        match answer {
            Some(visible) => {
                out_visible.write(u8::from(visible));
                StatusCode::Ok
            }
            None => no_world_status(),
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_get_bounding_client_rect(
    canvas: FfiEntity,
    element: FfiEntity,
    out_rect: Out<'_, FfiDomRect>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_rect", &out_rect) {
            return status;
        }
        let el = Entity::from(element);
        let live = with_instance_read(canvas, Some(el), |w, s| get_bounding_client_rect(w, s, el));
        let Some(res) = live.or_else(|| {
            with_dom_fallback(|fallback| fallback.get_bounding_client_rect(resolve_canvas_arg(canvas), el))
        }) else {
            return no_world_status();
        };
        match res {
            Ok(rect) => {
                out_rect.write(FfiDomRect {
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                });
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_get_scroll_offset(
    canvas: FfiEntity,
    element: FfiEntity,
    out_offset: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_offset", &out_offset) {
            return status;
        }
        let el = Entity::from(element);
        let live = with_instance_read(canvas, Some(el), |w, s| scroll_offset(w, s, el));
        let Some(res) =
            live.or_else(|| with_dom_fallback(|fallback| fallback.scroll_offset(resolve_canvas_arg(canvas), el)))
        else {
            return no_world_status();
        };
        match res {
            Ok([x, y]) => {
                out_offset.write(FfiVec2 { x, y });
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_set_scroll_offset(
    canvas: FfiEntity,
    element: FfiEntity,
    offset: FfiVec2,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        if !offset.x.is_finite() || !offset.y.is_finite() {
            set_last_error("scroll offset must be finite");
            return StatusCode::InvalidArgument;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| {
            let canvas_id = s.canvas;
            with_action_sink(w, |w, stream| {
                try_presentation_set_scroll_offset(w, s, stream, canvas_id, el, [offset.x, offset.y])
            })
        });
        finish_bool_write(
            world_res,
            |fb| fb.set_scroll_offset(canvas_entity, el, [offset.x, offset.y]),
            out_changed,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_focus(
    canvas: FfiEntity,
    element: FfiEntity,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| {
            let canvas_id = s.canvas;
            with_action_sink(w, |w, stream| try_presentation_focus(w, s, stream, canvas_id, el))
        });
        finish_bool_write(world_res, |fb| fb.focus(canvas_entity, el), out_changed)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_blur(
    canvas: FfiEntity,
    element: FfiEntity,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_world_mut(|w| {
            let resolved = resolve_canvas_in_world(w, canvas, el)?;
            blur_element(w, resolved, el).map_err(ui_error_status)
        });
        finish_bool_write(world_res, |fb| fb.blur(canvas_entity, el), out_changed)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_show_modal(
    canvas: FfiEntity,
    element: FfiEntity,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_world_mut(|w| {
            let resolved = resolve_canvas_in_world(w, canvas, el)?;
            show_modal(w, resolved, el, None).map_err(ui_error_status)
        });
        finish_bool_write(world_res, |fb| fb.show_modal(canvas_entity, el), out_changed)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_close(
    canvas: FfiEntity,
    element: FfiEntity,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_world_mut(|w| {
            let resolved = resolve_canvas_in_world(w, canvas, el)?;
            close_popup(w, resolved, el).map_err(ui_error_status)
        });
        finish_bool_write(world_res, |fb| fb.close(canvas_entity, el), out_changed)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_show_popover(
    canvas: FfiEntity,
    element: FfiEntity,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_world_mut(|w| {
            let resolved = resolve_canvas_in_world(w, canvas, el)?;
            show_popover(w, resolved, el, None).map_err(ui_error_status)
        });
        finish_bool_write(world_res, |fb| fb.show_popover(canvas_entity, el), out_changed)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_toggle_popover(
    canvas: FfiEntity,
    element: FfiEntity,
    has_force: u8,
    force: u8,
    out_open: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_open", &out_open) {
            return status;
        }
        let opt_force = (has_force != 0).then_some(force != 0);
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_world_mut(|w| {
            let resolved = resolve_canvas_in_world(w, canvas, el)?;
            toggle_popover(w, resolved, el, opt_force).map_err(ui_error_status)
        });
        finish_bool_write(
            world_res,
            |fb| fb.toggle_popover(canvas_entity, el, opt_force),
            out_open,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_scroll_into_view(
    canvas: FfiEntity,
    element: FfiEntity,
    block: u32,
    inline_align: u32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let Some(block) = UIScrollAlignment::from_u32(block) else {
            set_last_error("invalid block UIScrollAlignment");
            return StatusCode::InvalidArgument;
        };
        let Some(inline) = UIScrollAlignment::from_u32(inline_align) else {
            set_last_error("invalid inline UIScrollAlignment");
            return StatusCode::InvalidArgument;
        };
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_world_mut(|w| {
            let resolved = resolve_canvas_in_world(w, canvas, el)?;
            scroll_into_view(w, resolved, el, block, inline).map_err(ui_error_status)
        });
        finish_bool_write(
            world_res,
            |fb| fb.scroll_into_view(canvas_entity, el, block, inline),
            out_changed,
        )
    })
}

/// # Safety
/// `event_type_ptr` must point to `event_type_len` readable UTF-8 bytes when `event_type_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_add_event_listener(
    canvas: FfiEntity,
    element: FfiEntity,
    event_type_ptr: *const u8,
    event_type_len: i32,
    capture: u8,
    passive: u8,
    once: u8,
    callback_handle: u64,
    out_listener_id: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_listener_id", &out_listener_id) {
            return status;
        }
        // SAFETY: caller upholds `event_type_ptr` / `event_type_len` contract.
        let event_type = match unsafe { read_utf8_arg("event_type", event_type_ptr, event_type_len) } {
            Ok(event_type) => event_type,
            Err(status) => return status,
        };
        let Some(managed) = ManagedListener::new(callback_handle) else {
            set_last_error("callback handle must be non-zero");
            return StatusCode::InvalidArgument;
        };
        let options = UIListenerOptions::default()
            .with_capture(capture != 0)
            .with_passive(passive != 0)
            .with_once(once != 0);
        let el = Entity::from(element);
        let callback: Arc<dyn UIListenerCallback> = Arc::clone(&managed) as Arc<dyn UIListenerCallback>;
        let Some(res) = with_instance_write(canvas, Some(el), |w, s| {
            s.add_event_listener(w, el, event_type, options, callback)
        }) else {
            return no_world_status();
        };
        match res {
            Ok(id) => {
                managed.arm();
                out_listener_id.write(id.value());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_remove_event_listener(
    canvas: FfiEntity,
    element: FfiEntity,
    listener_id: u64,
    out_removed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_removed", &out_removed) {
            return status;
        }
        let el = Entity::from(element);
        let listener = ui_listener_id(listener_id);
        let Some(res) = with_instance_write(canvas, Some(el), |w, s| Ok(s.remove_event_listener(w, el, listener)))
        else {
            return no_world_status();
        };
        match res {
            Ok(removed) => {
                out_removed.write(u8::from(removed));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `event_ptr` must point to `event_len` readable bytes when `event_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_dispatch_event(
    canvas: FfiEntity,
    element: FfiEntity,
    event_ptr: *const u8,
    event_len: i32,
    out_not_canceled: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_not_canceled", &out_not_canceled) {
            return status;
        }
        // SAFETY: caller upholds `event_ptr` / `event_len` contract.
        let bytes = match unsafe { read_bytes_arg("event", event_ptr, event_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let mut event = match decode_ui_event(bytes, None, None, None) {
            Ok(event) => event,
            Err(err) => return codec_error_status(err),
        };
        let el = Entity::from(element);
        let Some(res) = with_world_mut(|w| {
            let resolved = resolve_canvas_in_world(w, canvas, el)?;
            dispatch_event(w, resolved, el, &mut event).map_err(ui_error_status)
        }) else {
            return no_world_status();
        };
        match res {
            Ok(not_canceled) => {
                out_not_canceled.write(u8::from(not_canceled));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}
