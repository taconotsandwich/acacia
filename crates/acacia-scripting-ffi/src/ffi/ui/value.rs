//! The typed value facets of a mounted element, addressed by authored id.
//!
//! Each entry point reads or writes one facet and answers a refused command
//! with a status the managed `Try` surface turns into `false`: an element that
//! offers no such facet is not a failed call, it is an answer. Arguments are
//! checked here first, so `InvalidArgument` never stands for both a malformed
//! call and a refusal.

use super::presentation::{
    element_of, mounted_state, mounted_state_mut, read_element_id, read_flag, refused,
};
use super::*;

/// Report the length of an element's writable text slot and, when the buffer
/// is large enough, copy the text into it.
///
/// `out_len` always ends up holding the whole length, so a caller that passed
/// too small a buffer learns the size to retry with from the same answer that
/// tells it the element has text at all. An element that holds no writable text
/// slot is refused, which is a different answer from an empty slot.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths, `out_len` must be
/// writable, and `out_text` must point to `out_capacity` writable bytes when
/// the capacity is greater than zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_get_text(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    out_text: *mut u8,
    out_capacity: i32,
    out_len: *mut i32,
) -> StatusCode {
    if out_len.is_null() || out_capacity < 0 || (out_capacity > 0 && out_text.is_null()) {
        set_last_error("invalid UI presentation text output buffer");
        return StatusCode::InvalidArgument;
    }
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(&state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        let text = match acacia_ui::presentation_text(&state, element) {
            Ok(text) => text,
            Err(error) => return refused(&element_id, "text", error),
        };
        let Ok(len) = i32::try_from(text.len()) else {
            set_last_error("UI presentation text is larger than the FFI can report");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_len = len;
        }
        if len > 0 && len <= out_capacity {
            unsafe {
                core::ptr::copy_nonoverlapping(text.as_ptr(), out_text, text.len());
            }
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Read a slider's value.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths, and `out_value`
/// must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_get_number(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    out_value: *mut f64,
) -> StatusCode {
    if out_value.is_null() {
        set_last_error("invalid UI presentation number output pointer");
        return StatusCode::InvalidArgument;
    }
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(&state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match acacia_ui::presentation_number(&state, element) {
            Ok(value) => {
                unsafe {
                    *out_value = value;
                }
                StatusCode::Ok
            }
            Err(error) => refused(&element_id, "number", error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Set a slider's value, clamped into the range it was authored with.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_set_number(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    value: f64,
) -> StatusCode {
    if !value.is_finite() {
        set_last_error("UI presentation number must be finite");
        return StatusCode::InvalidArgument;
    }
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state_mut(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match acacia_ui::set_presentation_number(state, element, value) {
            Ok(_) => StatusCode::Ok,
            Err(error) => refused(&element_id, "number", error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Read whether a two-state control is checked.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths, and `out_checked`
/// must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_get_checked(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    out_checked: *mut u8,
) -> StatusCode {
    unsafe {
        read_flag_facet(
            canvas_entity,
            element_id_ptr,
            element_id_len,
            out_checked,
            Facet::Checked,
        )
    }
}

/// Check or uncheck a two-state control.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_set_checked(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    checked: u8,
) -> StatusCode {
    unsafe {
        write_flag_facet(
            canvas_entity,
            element_id_ptr,
            element_id_len,
            checked,
            Facet::Checked,
        )
    }
}

/// Read whether an element responds to input.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths, and `out_enabled`
/// must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_get_enabled(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    out_enabled: *mut u8,
) -> StatusCode {
    unsafe {
        read_flag_facet(
            canvas_entity,
            element_id_ptr,
            element_id_len,
            out_enabled,
            Facet::Enabled,
        )
    }
}

/// Enable or disable an element.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_set_enabled(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    enabled: u8,
) -> StatusCode {
    unsafe {
        write_flag_facet(
            canvas_entity,
            element_id_ptr,
            element_id_len,
            enabled,
            Facet::Enabled,
        )
    }
}

/// Read whether the runtime gate on an element is open. An element the author
/// hid reports the gate it was given, not what it resolves to.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths, and `out_visible`
/// must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_get_visible(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    out_visible: *mut u8,
) -> StatusCode {
    unsafe {
        read_flag_facet(
            canvas_entity,
            element_id_ptr,
            element_id_len,
            out_visible,
            Facet::Visible,
        )
    }
}

/// Show or hide an element at runtime. Showing removes the runtime gate and
/// nothing else: an element the author hid stays hidden.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_set_visible(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    visible: u8,
) -> StatusCode {
    unsafe {
        write_flag_facet(
            canvas_entity,
            element_id_ptr,
            element_id_len,
            visible,
            Facet::Visible,
        )
    }
}

/// Read the position a single-selection element has selected.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths, and the output
/// pointers must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_get_selected_index(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    out_present: *mut u8,
    out_index: *mut i64,
) -> StatusCode {
    if out_present.is_null() || out_index.is_null() {
        set_last_error("invalid UI presentation selected index output pointers");
        return StatusCode::InvalidArgument;
    }
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(&state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match acacia_ui::presentation_selected_index(&state, element) {
            Ok(index) => {
                unsafe {
                    *out_present = u8::from(index.is_some());
                    *out_index = index.unwrap_or(0);
                }
                StatusCode::Ok
            }
            Err(error) => refused(&element_id, "selected index", error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Select the record at a position, or nothing when `present` is zero.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_set_selected_index(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    present: u8,
    index: i64,
) -> StatusCode {
    let present = match read_flag("selected index presence", present) {
        Ok(present) => present,
        Err(status) => return status,
    };
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state_mut(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        let selected = present.then_some(index);
        match acacia_ui::set_presentation_selected_index(state, element, selected) {
            Ok(_) => StatusCode::Ok,
            Err(error) => refused(&element_id, "selected index", error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// The boolean facets, which differ only in which one is read or written.
#[derive(Clone, Copy)]
enum Facet {
    Checked,
    Enabled,
    Visible,
}

impl Facet {
    fn name(self) -> &'static str {
        match self {
            Self::Checked => "checked",
            Self::Enabled => "enabled",
            Self::Visible => "visible",
        }
    }

    fn read(
        self,
        state: &acacia_ui::MountedUiInstance,
        element: acacia_ui::UiElementId,
    ) -> Result<bool, acacia_ui::UiCommandError> {
        match self {
            Self::Checked => acacia_ui::presentation_checked(state, element),
            Self::Enabled => acacia_ui::presentation_enabled(state, element),
            Self::Visible => acacia_ui::presentation_visible(state, element),
        }
    }

    fn write(
        self,
        state: &mut acacia_ui::MountedUiInstance,
        element: acacia_ui::UiElementId,
        value: bool,
    ) -> Result<bool, acacia_ui::UiCommandError> {
        match self {
            Self::Checked => acacia_ui::set_presentation_checked(state, element, value),
            Self::Enabled => acacia_ui::set_presentation_enabled(state, element, value),
            Self::Visible => acacia_ui::set_presentation_visible(state, element, value),
        }
    }
}

/// # Safety
///
/// String pointers must be valid for their declared lengths, and `out_value`
/// must be writable.
unsafe fn read_flag_facet(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    out_value: *mut u8,
    facet: Facet,
) -> StatusCode {
    if out_value.is_null() {
        set_last_error(&format!(
            "invalid UI presentation {} output pointer",
            facet.name()
        ));
        return StatusCode::InvalidArgument;
    }
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(&state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match facet.read(&state, element) {
            Ok(value) => {
                unsafe {
                    *out_value = u8::from(value);
                }
                StatusCode::Ok
            }
            Err(error) => refused(&element_id, facet.name(), error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
///
/// String pointers must be valid for their declared lengths.
unsafe fn write_flag_facet(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    value: u8,
    facet: Facet,
) -> StatusCode {
    let value = match read_flag(facet.name(), value) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state_mut(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match facet.write(state, element, value) {
            Ok(_) => StatusCode::Ok,
            Err(error) => refused(&element_id, facet.name(), error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}
