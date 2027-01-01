use acacia_core::engine::window_id_from_raw;
use acacia_ffi_abi::{ArgError, In, Out, copy_exact, query_out_slice, utf8};
use acacia_scripting_core::conversions::texture_ref;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{StatusCode, report};
use acacia_window::WindowCommand;
use acacia_window::engine::{check_set_window_icon_values, set_window_icon};

use super::{
    FFI_ERROR_BOOL, FFI_ERROR_ENUM, bool_from_u8, cursor_lock_from_u8, cursor_lock_to_u8, ensure_window_resources,
    present_mode_from_u8, present_mode_to_u8, window_error_status, window_mode_from_u8, window_mode_to_u8,
    window_theme_from_u8, window_theme_to_u8, with_dropped_files_by_id, with_window_state_by_id, write_window_command,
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
        // A negative side is as empty as a zero one, and the engine refuses both.
        let width = u32::try_from(width).unwrap_or(0);
        let height = u32::try_from(height).unwrap_or(0);
        write_window_command(WindowCommand::SetSize {
            id: window_id_from_raw(window_id),
            width,
            height,
        })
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
        write_window_command(WindowCommand::SetTitle {
            id: window_id_from_raw(window_id),
            title,
        })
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

        write_window_command(WindowCommand::SetFullscreen {
            id: window_id_from_raw(window_id),
            mode: fullscreen,
        })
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
        write_window_command(WindowCommand::SetResizable {
            id: window_id_from_raw(window_id),
            resizable,
        })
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
        write_window_command(WindowCommand::SetPresentMode {
            id: window_id_from_raw(window_id),
            mode,
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_is_cursor_visible_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| u8::from(state.shows_cursor())).unwrap_or(FFI_ERROR_BOOL)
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
        write_window_command(WindowCommand::SetCursorVisible {
            id: window_id_from_raw(window_id),
            visible,
        })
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

        write_window_command(WindowCommand::SetCursorGrab {
            id: window_id_from_raw(window_id),
            mode: cursor_lock,
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_request_close_by_id(window_id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_window_command(WindowCommand::RequestClose {
            id: window_id_from_raw(window_id),
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_request_attention_by_id(window_id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_window_command(WindowCommand::RequestAttention {
            id: window_id_from_raw(window_id),
        })
    })
}

/// The number of files and folders dropped on the window this frame, or -1
/// when the window is unknown.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_dropped_file_count_by_id(window_id: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        with_dropped_files_by_id(window_id, |paths| i32::try_from(paths.len()).unwrap_or(i32::MAX)).unwrap_or(-1)
    })
}

/// Copy the path of the `index`th file or folder dropped on the window this
/// frame as UTF-8.
///
/// Returns the byte length when the whole path fits, or its negated byte
/// length when `out_buf` is null, too small, or rejected, and `i32::MIN` when
/// the window is unknown or `index` is past the last path.
///
/// # Safety
///
/// `out_buf` must be null or point to at least `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_get_dropped_file_by_id(
    window_id: u64,
    index: i32,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                Default::default()
            }
        };
        let Some(path) = with_dropped_files_by_id(window_id, |paths| {
            usize::try_from(index).ok().and_then(|index| paths.get(index)).cloned()
        }) else {
            return i32::MIN;
        };
        let Some(path) = path else {
            set_last_error("dropped file index out of range");
            return i32::MIN;
        };
        let required = path.len().min(i32::MAX as usize) as i32;
        if copy_exact(out, path.as_bytes()).is_complete() {
            required
        } else {
            -required
        }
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
        write_window_command(WindowCommand::SetTheme {
            id: window_id_from_raw(window_id),
            theme,
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_is_maximized_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| u8::from(state.maximized)).unwrap_or(FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_maximized_by_id(window_id: u64, maximized: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let maximized = match bool_from_u8(maximized, "maximized") {
            Ok(value) => value,
            Err(status) => return status,
        };
        write_window_command(WindowCommand::SetMaximized {
            id: window_id_from_raw(window_id),
            maximized,
        })
    })
}

/// Write the window's minimum client area size into `out_width` and
/// `out_height`, and return 1, or return 0 when the window has no minimum and
/// 255 when the window is unknown or an output is null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_min_size_by_id(
    window_id: u64,
    out_width: Out<'_, i32>,
    out_height: Out<'_, i32>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        for (name, null) in [("out_width", out_width.is_null()), ("out_height", out_height.is_null())] {
            if null {
                report(name, ArgError::Null { len: None });
                return FFI_ERROR_BOOL;
            }
        }
        match with_window_state_by_id(window_id, |state| state.min_size) {
            Some(Some([width, height])) => {
                out_width.write(width.min(i32::MAX as u32) as i32);
                out_height.write(height.min(i32::MAX as u32) as i32);
                1
            }
            Some(None) => 0,
            None => FFI_ERROR_BOOL,
        }
    })
}

/// Set the window's minimum client area size in physical pixels, or with
/// `has_min_size` 0 let it be made as small as the platform allows.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_min_size_by_id(
    window_id: u64,
    has_min_size: u8,
    width: i32,
    height: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let has_min_size = match bool_from_u8(has_min_size, "has min size") {
            Ok(value) => value,
            Err(status) => return status,
        };
        // A negative side is as empty as a zero one, and the engine refuses both.
        let size = has_min_size.then(|| [u32::try_from(width).unwrap_or(0), u32::try_from(height).unwrap_or(0)]);
        write_window_command(WindowCommand::SetMinSize {
            id: window_id_from_raw(window_id),
            size,
        })
    })
}

/// Write where the window's client area sits on the desktop, in physical
/// pixels, into `out_x` and `out_y`, and return 1, or return 0 when the
/// platform does not say and 255 when the window is unknown or an output is
/// null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_position_by_id(window_id: u64, out_x: Out<'_, i32>, out_y: Out<'_, i32>) -> u8 {
    acacia_ffi_abi::guard(|| {
        for (name, null) in [("out_x", out_x.is_null()), ("out_y", out_y.is_null())] {
            if null {
                report(name, ArgError::Null { len: None });
                return FFI_ERROR_BOOL;
            }
        }
        match with_window_state_by_id(window_id, |state| state.desktop_origin) {
            Some(Some([x, y])) => {
                out_x.write(x);
                out_y.write(y);
                1
            }
            Some(None) => 0,
            None => FFI_ERROR_BOOL,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_position_by_id(window_id: u64, x: i32, y: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_window_command(WindowCommand::SetPosition {
            id: window_id_from_raw(window_id),
            position: [x, y],
        })
    })
}

/// Return 1 when the platform is currently holding a keep-screen-awake request
/// for `window_id`, 0 when not, or 255 when the window is unknown.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_keep_screen_awake_by_id(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_window_state_by_id(window_id, |state| u8::from(state.keep_screen_awake)).unwrap_or(FFI_ERROR_BOOL)
    })
}

/// Request that the platform keep the screen awake while `window_id` is open,
/// or release that request.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_keep_screen_awake_by_id(window_id: u64, keep_awake: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let keep_awake = match bool_from_u8(keep_awake, "keep screen awake") {
            Ok(value) => value,
            Err(status) => return status,
        };
        write_window_command(WindowCommand::SetKeepScreenAwake {
            id: window_id_from_raw(window_id),
            keep_awake,
        })
    })
}

/// Set `window_id`'s icon from `icon` (a texture asset or runtime texture), or
/// restore the platform default icon when `icon` is empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_icon_by_id(window_id: u64, icon: In<'_, FfiTextureRef>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let texture = match texture_ref("icon", icon) {
            Ok(texture) => texture,
            Err(status) => return status,
        };
        if let Err(error) = check_set_window_icon_values(texture) {
            return window_error_status(&error);
        }
        with_world_mut(|world| {
            ensure_window_resources(world);
            match set_window_icon(world, window_id_from_raw(window_id), texture) {
                Ok(()) => StatusCode::Ok,
                Err(error) => window_error_status(&error),
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
