use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;
use acacia_window::{WindowCommand, WindowId};

use super::{
    bool_from_u8, cursor_lock_from_u8, cursor_lock_to_u8, fullscreen_from_u8, fullscreen_to_u8,
    read_string, update_state_and_queue_by_id, with_window_state_by_id, write_string,
    FFI_ERROR_BOOL, FFI_ERROR_ENUM,
};

#[no_mangle]
pub extern "C" fn acacia_window_get_width_by_id(window_id: u64) -> i32 {
    with_window_state_by_id(window_id, |state| state.width.min(i32::MAX as u32) as i32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_window_get_height_by_id(window_id: u64) -> i32 {
    with_window_state_by_id(window_id, |state| state.height.min(i32::MAX as u32) as i32)
        .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_size_by_id(
    window_id: u64,
    width: i32,
    height: i32,
) -> StatusCode {
    if width <= 0 || height <= 0 {
        set_last_error("window size must be greater than zero");
        return StatusCode::InvalidArgument;
    }

    let width = width as u32;
    let height = height as u32;
    update_state_and_queue_by_id(
        window_id,
        |state| {
            state.width = width;
            state.height = height;
            state.resized = true;
        },
        WindowCommand::SetSize {
            id: WindowId(window_id),
            width,
            height,
        },
    )
}

/// # Safety
///
/// `out_buf` must be null or point to at least `buf_len` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_window_get_title_by_id(
    window_id: u64,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    let Some(title) = with_window_state_by_id(window_id, |state| state.title.clone()) else {
        return i32::MIN;
    };
    unsafe { write_string(&title, out_buf, buf_len) }
}

/// # Safety
///
/// `ptr` must point to `len` valid UTF-8 bytes unless `len` is zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_window_set_title_by_id(
    window_id: u64,
    ptr: *const u8,
    len: i32,
) -> StatusCode {
    let title = match unsafe { read_string(ptr, len) } {
        Ok(value) => value,
        Err(status) => return status,
    };
    if title.trim().is_empty() {
        set_last_error("window title must not be empty");
        return StatusCode::InvalidArgument;
    }
    let command_title = title.clone();
    update_state_and_queue_by_id(
        window_id,
        |state| state.title = title.clone(),
        WindowCommand::SetTitle {
            id: WindowId(window_id),
            title: command_title,
        },
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_get_scale_factor_by_id(window_id: u64) -> f64 {
    with_window_state_by_id(window_id, |state| state.scale_factor).unwrap_or(f64::NAN)
}

#[no_mangle]
pub extern "C" fn acacia_window_is_focused_by_id(window_id: u64) -> u8 {
    with_window_state_by_id(window_id, |state| u8::from(state.focused)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_is_minimized_by_id(window_id: u64) -> u8 {
    with_window_state_by_id(window_id, |state| u8::from(state.minimized)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_get_presentation_wait_seconds_by_id(window_id: u64) -> f64 {
    with_window_state_by_id(window_id, |state| state.presentation_wait_seconds).unwrap_or(f64::NAN)
}

#[no_mangle]
pub extern "C" fn acacia_window_is_close_requested_by_id(window_id: u64) -> u8 {
    with_window_state_by_id(window_id, |state| u8::from(state.close_requested))
        .unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_is_resized_this_frame_by_id(window_id: u64) -> u8 {
    with_window_state_by_id(window_id, |state| u8::from(state.resized)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_get_mode_by_id(window_id: u64) -> u8 {
    with_window_state_by_id(window_id, |state| fullscreen_to_u8(state.fullscreen))
        .unwrap_or(FFI_ERROR_ENUM)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_mode_by_id(window_id: u64, mode: u8) -> StatusCode {
    let Some(fullscreen) = fullscreen_from_u8(mode) else {
        set_last_error("invalid window mode");
        return StatusCode::InvalidArgument;
    };

    update_state_and_queue_by_id(
        window_id,
        |state| state.fullscreen = fullscreen,
        WindowCommand::SetFullscreen {
            id: WindowId(window_id),
            mode: fullscreen,
        },
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_is_resizable_by_id(window_id: u64) -> u8 {
    with_window_state_by_id(window_id, |state| u8::from(state.resizable)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_resizable_by_id(window_id: u64, resizable: u8) -> StatusCode {
    let resizable = match bool_from_u8(resizable, "resizable") {
        Ok(value) => value,
        Err(status) => return status,
    };
    update_state_and_queue_by_id(
        window_id,
        |state| state.resizable = resizable,
        WindowCommand::SetResizable {
            id: WindowId(window_id),
            resizable,
        },
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_is_vsync_enabled_by_id(window_id: u64) -> u8 {
    with_window_state_by_id(window_id, |state| u8::from(state.vsync)).unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_vsync_by_id(window_id: u64, vsync: u8) -> StatusCode {
    let vsync = match bool_from_u8(vsync, "vsync") {
        Ok(value) => value,
        Err(status) => return status,
    };
    update_state_and_queue_by_id(
        window_id,
        |state| state.vsync = vsync,
        WindowCommand::SetVsync {
            id: WindowId(window_id),
            vsync,
        },
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_is_cursor_visible_by_id(window_id: u64) -> u8 {
    with_window_state_by_id(window_id, |state| u8::from(state.cursor_visible))
        .unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_cursor_visible_by_id(
    window_id: u64,
    visible: u8,
) -> StatusCode {
    let visible = match bool_from_u8(visible, "cursor visible") {
        Ok(value) => value,
        Err(status) => return status,
    };
    update_state_and_queue_by_id(
        window_id,
        |state| state.cursor_visible = visible,
        WindowCommand::SetCursorVisible {
            id: WindowId(window_id),
            visible,
        },
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_get_cursor_lock_mode_by_id(window_id: u64) -> u8 {
    with_window_state_by_id(window_id, |state| cursor_lock_to_u8(state.cursor_grab))
        .unwrap_or(FFI_ERROR_ENUM)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_cursor_lock_mode_by_id(window_id: u64, mode: u8) -> StatusCode {
    let Some(cursor_lock) = cursor_lock_from_u8(mode) else {
        set_last_error("invalid cursor lock mode");
        return StatusCode::InvalidArgument;
    };

    update_state_and_queue_by_id(
        window_id,
        |state| state.cursor_grab = cursor_lock,
        WindowCommand::SetCursorGrab {
            id: WindowId(window_id),
            mode: cursor_lock,
        },
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_is_text_input_enabled_by_id(window_id: u64) -> u8 {
    with_window_state_by_id(window_id, |state| u8::from(state.text_input_enabled))
        .unwrap_or(FFI_ERROR_BOOL)
}

#[no_mangle]
pub extern "C" fn acacia_window_set_text_input_enabled_by_id(
    window_id: u64,
    enabled: u8,
) -> StatusCode {
    let enabled = match bool_from_u8(enabled, "text input enabled") {
        Ok(value) => value,
        Err(status) => return status,
    };
    update_state_and_queue_by_id(
        window_id,
        |state| state.text_input_enabled = enabled,
        WindowCommand::SetTextInputEnabled {
            id: WindowId(window_id),
            enabled,
        },
    )
}

#[no_mangle]
pub extern "C" fn acacia_window_request_close_by_id(window_id: u64) -> StatusCode {
    update_state_and_queue_by_id(
        window_id,
        |state| state.close_requested = true,
        WindowCommand::RequestClose {
            id: WindowId(window_id),
        },
    )
}
