use acacia_ffi_abi::{copy_exact, query_out_slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};
use acacia_window::{WindowCommand, WindowId};

use super::{
    FFI_ERROR_BOOL, FFI_ERROR_ENUM, bool_from_u8, cursor_lock_from_u8, cursor_lock_to_u8, present_mode_from_u8,
    present_mode_to_u8, update_state_and_queue_by_id, window_mode_from_u8, window_mode_to_u8, window_theme_from_u8,
    window_theme_to_u8, with_window_state_by_id,
};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_width_by_id(window_id: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| state.width.min(i32::MAX as u32) as i32).unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_height_by_id(window_id: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| state.height.min(i32::MAX as u32) as i32).unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_size_by_id(window_id: u64, width: i32, height: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
    })
}

/// Copy the window title as UTF-8.
///
/// Returns the byte length when the whole title fits, or its negated byte
/// length when `out_buf` is null, too small, or rejected. A rejected buffer
/// also sets the last error.
///
/// # Safety
///
/// `out_buf` must be null or point to at least `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_get_title_by_id(window_id: u64, out_buf: *mut u8, buf_len: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                Default::default()
            }
        };
        let Some(title) = with_window_state_by_id(window_id, |state| state.title.clone()) else {
            return i32::MIN;
        };
        let required = title.len().min(i32::MAX as usize) as i32;
        if copy_exact(out, title.as_bytes()).is_complete() {
            required
        } else {
            -required
        }
    })
}

/// # Safety
///
/// `ptr` must point to `len` readable bytes unless `len` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_set_title_by_id(window_id: u64, ptr: *const u8, len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `ptr` as `len` readable UTF-8 bytes.
        let title = match unsafe { utf8(ptr, len) } {
            Ok(value) => value.to_owned(),
            Err(err) => return report("ptr", err),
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_scale_factor_by_id(window_id: u64) -> f64 {
    acacia_ffi_abi::guard(|| with_window_state_by_id(window_id, |state| state.scale_factor).unwrap_or(f64::NAN))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_is_focused_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| u8::from(state.focused)).unwrap_or(FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_is_minimized_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| u8::from(state.minimized)).unwrap_or(FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_presentation_wait_seconds_by_id(window_id: u64) -> f64 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| state.presentation_wait_seconds).unwrap_or(f64::NAN)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_is_close_requested_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| u8::from(state.close_requested)).unwrap_or(FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_is_resized_this_frame_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| u8::from(state.resized)).unwrap_or(FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_mode_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| window_mode_to_u8(state.fullscreen)).unwrap_or(FFI_ERROR_ENUM)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_mode_by_id(window_id: u64, mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(fullscreen) = window_mode_from_u8(mode) else {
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_is_resizable_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| u8::from(state.resizable)).unwrap_or(FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_resizable_by_id(window_id: u64, resizable: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_present_mode_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| present_mode_to_u8(state.present_mode)).unwrap_or(FFI_ERROR_ENUM)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_present_mode_by_id(window_id: u64, mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(mode) = present_mode_from_u8(mode) else {
            set_last_error("invalid present mode");
            return StatusCode::InvalidArgument;
        };
        update_state_and_queue_by_id(
            window_id,
            |state| state.present_mode = mode,
            WindowCommand::SetPresentMode {
                id: WindowId(window_id),
                mode,
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_is_cursor_visible_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| u8::from(state.cursor_visible)).unwrap_or(FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_cursor_visible_by_id(window_id: u64, visible: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let visible = match bool_from_u8(visible, "cursor visible") {
            Ok(value) => value,
            Err(status) => return status,
        };
        update_state_and_queue_by_id(
            window_id,
            |_| {},
            WindowCommand::SetCursorVisible {
                id: WindowId(window_id),
                visible,
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_cursor_lock_mode_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| cursor_lock_to_u8(state.cursor_grab)).unwrap_or(FFI_ERROR_ENUM)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_cursor_lock_mode_by_id(window_id: u64, mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(cursor_lock) = cursor_lock_from_u8(mode) else {
            set_last_error("invalid cursor lock mode");
            return StatusCode::InvalidArgument;
        };

        update_state_and_queue_by_id(
            window_id,
            |_| {},
            WindowCommand::SetCursorGrab {
                id: WindowId(window_id),
                mode: cursor_lock,
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_request_close_by_id(window_id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        update_state_and_queue_by_id(
            window_id,
            |state| state.close_requested = true,
            WindowCommand::RequestClose {
                id: WindowId(window_id),
            },
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_theme_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| window_theme_to_u8(state.theme)).unwrap_or(FFI_ERROR_ENUM)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_theme_by_id(window_id: u64, theme: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(theme) = window_theme_from_u8(theme) else {
            set_last_error("invalid window theme");
            return StatusCode::InvalidArgument;
        };
        update_state_and_queue_by_id(
            window_id,
            |state| state.theme = theme,
            WindowCommand::SetTheme {
                id: WindowId(window_id),
                theme,
            },
        )
    })
}
