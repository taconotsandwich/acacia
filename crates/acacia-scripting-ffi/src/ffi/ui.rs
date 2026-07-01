use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

use acacia_ui_layout::DirtyFlags;

#[path = "ui/helpers.rs"]
mod helpers;

use helpers::{
    decode_element_handle, encode_element_handle, find_canvas_entity, optional_entity_to_bits,
    push_ui_event, read_str, remove_node_attribute, render_mode_to_u8, scale_mode_to_u8,
    screen_match_mode_to_u8, set_node_attribute, sync_class_attribute, u8_to_render_mode,
    u8_to_scale_mode, u8_to_screen_match_mode, ui_document_handle, validate_canvas_world_settings,
    validate_screen_space_camera_target, validate_target_camera, validate_target_window,
    validate_world_placement, validate_world_space_placement, write_string_out,
};
pub use helpers::{FfiUiCanvas, FfiUiEvent};

#[path = "ui/canvas.rs"]
mod canvas;
pub use canvas::*;

#[path = "ui/query.rs"]
mod query;
pub use query::*;

#[path = "ui/element.rs"]
mod element;
pub use element::*;

// ---------------------------------------------------------------------------
// Element state and UI events
// ---------------------------------------------------------------------------

/// # Safety
///
/// `out_state` must point to a valid, writable `u8`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_element_get_pseudo_state(
    element_handle: u64,
    out_state: *mut u8,
) -> StatusCode {
    if out_state.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let (entity_index, dom_index) = decode_element_handle(element_handle);

    match with_world(|world| {
        let store = match world.get_resource::<acacia_ui::UiDocumentStore>() {
            Some(s) => s,
            None => {
                set_last_error("UiDocumentStore resource not found");
                return StatusCode::InternalError;
            }
        };
        let entity = match find_canvas_entity(store, entity_index) {
            Some(e) => e,
            None => {
                set_last_error("canvas entity not found for element handle");
                return StatusCode::InvalidArgument;
            }
        };
        let state = match store.get(entity) {
            Some(s) => s,
            None => {
                set_last_error("canvas state not found");
                return StatusCode::InternalError;
            }
        };
        if (dom_index as usize) >= state.dom.nodes.len() {
            set_last_error("dom node index out of bounds");
            return StatusCode::InvalidArgument;
        }
        unsafe {
            *out_state = state.dom.node(dom_index).pseudo_state.bits();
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

/// # Safety
///
/// `out_events` must point to `out_capacity` writable events when capacity is
/// greater than zero. The function drains the events it copies.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_events_read(
    out_events: *mut FfiUiEvent,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 || (out_events.is_null() && out_capacity > 0) {
        set_last_error("invalid UI event output buffer");
        return -1;
    }
    if out_capacity == 0 {
        return 0;
    }

    with_world_mut(|world| {
        let Some(queue) = world.get_resource_mut::<acacia_ui::UiEventQueue>() else {
            return 0;
        };
        let count = (out_capacity as usize).min(queue.events.len());
        for (index, event) in queue.events.drain(0..count).enumerate() {
            let canvas_entity = FfiEntity::from(event.canvas).0;
            let ffi = FfiUiEvent {
                event_type: event.event_type as u8,
                canvas_entity,
                element_handle: encode_element_handle(canvas_entity, event.dom_index),
                x: event.position[0],
                y: event.position[1],
                dx: event.delta[0],
                dy: event.delta[1],
                button: event.button,
            };
            unsafe {
                out_events.add(index).write(ffi);
            }
        }
        count as i32
    })
    .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// String deallocation
// ---------------------------------------------------------------------------

/// # Safety
///
/// `ptr` and `len` must describe a boxed byte slice previously returned by
/// one of the `get_text`, `get_attribute`, or `get_style` functions.
/// Calling this with any other pointer/length is undefined behavior.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_free_string(ptr: *const u8, len: i32) -> StatusCode {
    if !ptr.is_null() && len > 0 {
        let _ = unsafe {
            Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                ptr as *mut u8,
                len as usize,
            ))
        };
    }
    StatusCode::Ok
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "ui/tests.rs"]
mod tests;
