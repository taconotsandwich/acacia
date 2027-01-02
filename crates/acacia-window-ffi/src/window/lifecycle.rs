use acacia_ffi_abi::{ArgError, In, Out, copy_exact, query_out_slice, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};
use acacia_window::engine::{check_window_descriptor_values, create_window};
use acacia_window::{PRIMARY_WINDOW_ID, WindowDescriptor, WindowSize, Windows};

use super::{
    FFI_ERROR_BOOL, bool_from_u8, cursor_lock_from_u8, ensure_window_resources, present_mode_from_u8,
    window_error_status, window_mode_from_u8, window_theme_from_u8,
};
use crate::ffi_types::FfiWindowDescriptor;

fn descriptor_from_ffi(ffi: &FfiWindowDescriptor, title: &str) -> Result<WindowDescriptor, StatusCode> {
    let Some(mode) = window_mode_from_u8(ffi.mode) else {
        set_last_error("invalid window mode");
        return Err(StatusCode::InvalidArgument);
    };
    let resizable = bool_from_u8(ffi.resizable, "resizable")?;
    let transparent = bool_from_u8(ffi.transparent, "transparent")?;
    let decorations = bool_from_u8(ffi.decorations, "decorations")?;
    let click_through = bool_from_u8(ffi.click_through, "click through")?;
    let fit_primary_monitor = bool_from_u8(ffi.fit_primary_monitor, "fit primary monitor")?;
    let always_on_top = bool_from_u8(ffi.always_on_top, "always on top")?;
    let Some(present_mode) = present_mode_from_u8(ffi.present_mode) else {
        set_last_error("invalid present mode");
        return Err(StatusCode::InvalidArgument);
    };
    let cursor_visible = bool_from_u8(ffi.cursor_visible, "cursor visible")?;
    let Some(theme) = window_theme_from_u8(ffi.theme) else {
        set_last_error("invalid window theme");
        return Err(StatusCode::InvalidArgument);
    };
    let Some(cursor_lock_mode) = cursor_lock_from_u8(ffi.cursor_lock_mode) else {
        set_last_error("invalid cursor lock mode");
        return Err(StatusCode::InvalidArgument);
    };

    // A negative side is as empty as a zero one, and the engine refuses both.
    let size = WindowSize::new(
        u32::try_from(ffi.width).unwrap_or(0),
        u32::try_from(ffi.height).unwrap_or(0),
    );
    Ok(WindowDescriptor::default()
        .with_title(title)
        .with_size(size)
        .with_resizable(resizable)
        .with_transparent(transparent)
        .with_decorations(decorations)
        .with_click_through(click_through)
        .with_fit_primary_monitor(fit_primary_monitor)
        .with_always_on_top(always_on_top)
        .with_mode(mode)
        .with_present_mode(present_mode)
        .with_cursor_visible(cursor_visible)
        .with_cursor_lock_mode(cursor_lock_mode)
        .with_theme(theme))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_primary_id() -> u64 {
    acacia_ffi_abi::guard(|| PRIMARY_WINDOW_ID.value())
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_exists(window_id: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        let id = acacia_core::engine::window_id_from_raw(window_id);
        match read_resource_optional::<Windows, _>(|windows| u8::from(windows.contains(id))) {
            Some(Some(exists)) => exists,
            Some(None) => u8::from(id == PRIMARY_WINDOW_ID),
            None => {
                set_last_error("no world pointer set");
                FFI_ERROR_BOOL
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_count() -> i32 {
    acacia_ffi_abi::guard(|| {
        match read_resource_optional::<Windows, _>(|windows| windows.len().min(i32::MAX as usize) as i32) {
            Some(Some(count)) => count,
            Some(None) => 1,
            None => {
                set_last_error("no world pointer set");
                i32::MIN
            }
        }
    })
}

/// # Safety
///
/// When non-null, `out_ids` must point to at least `out_len` writable `u64`
/// values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_get_ids(out_ids: *mut u64, out_len: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ids` as `out_len` writable ids, or null to query the count.
        let out = match unsafe { query_out_slice(out_ids, out_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ids", err);
                return i32::MIN;
            }
        };

        let ids = match read_resource_optional::<Windows, _>(|windows| {
            windows.ids().map(|id| id.value()).collect::<Vec<_>>()
        }) {
            Some(Some(ids)) => ids,
            Some(None) => vec![PRIMARY_WINDOW_ID.value()],
            None => {
                set_last_error("no world pointer set");
                return i32::MIN;
            }
        };

        let required = ids.len().min(i32::MAX as usize) as i32;
        if copy_exact(out, &ids).is_complete() {
            required
        } else {
            -required
        }
    })
}

/// # Safety
///
/// `title_ptr` points to `title_len` readable bytes, or `title_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_create(
    title_ptr: *const u8,
    title_len: i32,
    descriptor: In<'_, FfiWindowDescriptor>,
    out_window_id: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_window_id.is_null() {
            return report("out_window_id", ArgError::Null { len: None });
        }
        let descriptor = match required(descriptor) {
            Ok(descriptor) => descriptor,
            Err(err) => return report("descriptor", err),
        };
        // SAFETY: C# passes `title_ptr` as `title_len` readable UTF-8 bytes.
        let title = match unsafe { utf8(title_ptr, title_len) } {
            Ok(title) => title,
            Err(err) => return report("title_ptr", err),
        };
        let descriptor = match descriptor_from_ffi(descriptor, title) {
            Ok(descriptor) => descriptor,
            Err(status) => return status,
        };
        // A value is judged before the world is, so a bad one is refused even
        // with no world bound.
        if let Err(error) = check_window_descriptor_values(&descriptor) {
            return window_error_status(&error);
        }

        with_world_mut(|world| {
            ensure_window_resources(world);
            match create_window(world, descriptor) {
                Ok(id) => {
                    out_window_id.write(id.value());
                    StatusCode::Ok
                }
                Err(error) => window_error_status(&error),
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
