use super::helpers::{control_id_for, decode_str};
use acacia_input::InputResource;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiBool, FfiVec2, StatusCode};

// ---------------------------------------------------------------------------
// Raw mouse queries
// ---------------------------------------------------------------------------

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_mouse_is_down(
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Mouse/{button}");
        match control_id_for(&input, &path) {
            Some(id) => FfiBool::from(input.raw_state.mouse.is_down(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_mouse_is_held(
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Mouse/{button}");
        match control_id_for(&input, &path) {
            Some(id) => FfiBool::from(input.raw_state.mouse.is_held(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_mouse_is_up(
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Mouse/{button}");
        match control_id_for(&input, &path) {
            Some(id) => FfiBool::from(input.raw_state.mouse.is_up(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out` must point to a valid writable `FfiVec2`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_mouse_position(out: *mut FfiVec2) -> StatusCode {
    if out.is_null() {
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let p = input.raw_state.mouse.position;
        unsafe { *out = FfiVec2 { x: p[0], y: p[1] } };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out = FfiVec2 { x: 0.0, y: 0.0 } };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// `out` must point to a valid writable `FfiVec2`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_mouse_delta(out: *mut FfiVec2) -> StatusCode {
    if out.is_null() {
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let d = input.raw_state.mouse.delta;
        unsafe { *out = FfiVec2 { x: d[0], y: d[1] } };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out = FfiVec2 { x: 0.0, y: 0.0 } };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// `out` must point to a valid writable `FfiVec2`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_mouse_scroll_delta(out: *mut FfiVec2) -> StatusCode {
    if out.is_null() {
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let s = input.raw_state.mouse.scroll_delta;
        unsafe { *out = FfiVec2 { x: s[0], y: s[1] } };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out = FfiVec2 { x: 0.0, y: 0.0 } };
            StatusCode::Ok
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_mouse_locked() -> FfiBool {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(input.raw_state.mouse.locked)
    })
    .unwrap_or(FfiBool::FALSE)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_mouse_visible() -> FfiBool {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(input.raw_state.mouse.visible)
    })
    .unwrap_or(FfiBool::TRUE)
}
