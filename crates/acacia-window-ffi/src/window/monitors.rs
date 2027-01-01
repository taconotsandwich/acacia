//! The C ABI of the monitor list, and of the monitor a window is on and the
//! video mode it holds.

use acacia_ffi_abi::{ArgError, Out, copy_exact, query_out_slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{StatusCode, report};
use acacia_window::{MonitorInfo, Monitors, VideoMode, WindowCommand};

use super::{FFI_ERROR_BOOL, with_window_state_by_id, write_window_command};
use crate::ffi_types::FfiMonitorInfo;

/// Read the monitor at `index` of the list, as `Ok(None)` past its end. A
/// world whose backend has reported nothing lists nothing.
fn read_monitor<T>(index: i32, read: impl FnOnce(&MonitorInfo) -> T) -> Result<Option<T>, StatusCode> {
    let found = read_resource_optional::<Monitors, _>(|monitors| {
        usize::try_from(index)
            .ok()
            .and_then(|index| monitors.list().get(index))
            .map(read)
    });
    match found {
        Some(found) => Ok(found.flatten()),
        None => {
            set_last_error("no world pointer set");
            Err(StatusCode::InternalError)
        }
    }
}

fn monitor_index_out_of_range() -> StatusCode {
    set_last_error("monitor index out of range");
    StatusCode::InvalidArgument
}

/// A count or a side in pixels as the C ABI carries it.
fn to_i32<T: TryInto<i32>>(value: T) -> i32 {
    value.try_into().unwrap_or(i32::MAX)
}

/// A side or a rate from the C ABI, where a negative one is as empty as zero.
fn from_i32(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn write_video_mode(mode: VideoMode, width: Out<'_, i32>, height: Out<'_, i32>, refresh_rate: Out<'_, i32>) {
    width.write(to_i32(mode.width));
    height.write(to_i32(mode.height));
    refresh_rate.write(to_i32(mode.refresh_rate_millihertz));
}

/// Report the first null among the outputs of a video mode.
fn null_video_mode_output(width: &Out<'_, i32>, height: &Out<'_, i32>, refresh_rate: &Out<'_, i32>) -> bool {
    for (name, null) in [
        ("out_width", width.is_null()),
        ("out_height", height.is_null()),
        ("out_refresh_rate_millihertz", refresh_rate.is_null()),
    ] {
        if null {
            report(name, ArgError::Null { len: None });
            return true;
        }
    }
    false
}

/// Write the generation of the monitor list, which is zero until the window
/// backend first reports.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_monitors_get_generation(out_generation: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_generation.is_null() {
            return report("out_generation", ArgError::Null { len: None });
        }
        match read_resource_optional::<Monitors, _>(Monitors::generation) {
            Some(generation) => {
                out_generation.write(generation.unwrap_or(0));
                StatusCode::Ok
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Return how many monitors the list has, or -1 on FFI error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_monitors_count() -> i32 {
    acacia_ffi_abi::guard(
        || match read_resource_optional::<Monitors, _>(|monitors| monitors.list().len()) {
            Some(len) => to_i32(len.unwrap_or(0)),
            None => {
                set_last_error("no world pointer set");
                -1
            }
        },
    )
}

/// Write what the list says of the monitor at `index`, but for its name and
/// its video modes, which have reads of their own. A refresh rate the
/// platform does not report is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_monitors_get(index: i32, out_info: Out<'_, FfiMonitorInfo>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_info.is_null() {
            return report("out_info", ArgError::Null { len: None });
        }
        let info = read_monitor(index, |monitor| {
            let [position_x, position_y] = monitor.position.unwrap_or_default().to_array();
            FfiMonitorInfo {
                scale_factor: monitor.scale_factor,
                position_x,
                position_y,
                width: to_i32(monitor.width),
                height: to_i32(monitor.height),
                refresh_rate_millihertz: to_i32(monitor.refresh_rate_millihertz.unwrap_or(0)),
                video_mode_count: to_i32(monitor.video_modes.len()),
                has_position: u8::from(monitor.position.is_some()),
                is_primary: u8::from(monitor.is_primary),
            }
        });
        match info {
            Ok(Some(info)) => {
                out_info.write(info);
                StatusCode::Ok
            }
            Ok(None) => monitor_index_out_of_range(),
            Err(status) => status,
        }
    })
}

/// Copy the name of the monitor at `index` as UTF-8.
///
/// Returns the byte length when the whole name fits, or its negated byte
/// length when `out_buf` is null, too small, or rejected, and `i32::MIN` on
/// FFI error or when `index` is past the last monitor.
///
/// # Safety
///
/// `out_buf` must be null or point to at least `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_monitors_get_name(index: i32, out_buf: *mut u8, buf_len: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                Default::default()
            }
        };
        let name = match read_monitor(index, |monitor| monitor.name.clone()) {
            Ok(Some(name)) => name,
            Ok(None) => {
                monitor_index_out_of_range();
                return i32::MIN;
            }
            Err(_) => return i32::MIN,
        };
        let required = name.len().min(i32::MAX as usize) as i32;
        if copy_exact(out, name.as_bytes()).is_complete() {
            required
        } else {
            -required
        }
    })
}

/// Write the `mode_index`th video mode of the monitor at `index`, smallest
/// first.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_monitors_get_video_mode(
    index: i32,
    mode_index: i32,
    out_width: Out<'_, i32>,
    out_height: Out<'_, i32>,
    out_refresh_rate_millihertz: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if null_video_mode_output(&out_width, &out_height, &out_refresh_rate_millihertz) {
            return StatusCode::InvalidArgument;
        }
        let mode = read_monitor(index, |monitor| {
            usize::try_from(mode_index)
                .ok()
                .and_then(|mode_index| monitor.video_modes.get(mode_index))
                .copied()
        });
        match mode {
            Ok(Some(Some(mode))) => {
                write_video_mode(mode, out_width, out_height, out_refresh_rate_millihertz);
                StatusCode::Ok
            }
            Ok(Some(None)) => {
                set_last_error("video mode index out of range");
                StatusCode::InvalidArgument
            }
            Ok(None) => monitor_index_out_of_range(),
            Err(status) => status,
        }
    })
}

/// Copy the name of the monitor a window is on as UTF-8.
///
/// Returns the byte length when the whole name fits, or its negated byte
/// length when `out_buf` is null, too small, or rejected; zero where the
/// platform does not say which monitor the window is on, since no monitor has
/// an empty name; and `i32::MIN` when the window is unknown.
///
/// # Safety
///
/// `out_buf` must be null or point to at least `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_get_monitor_by_id(window_id: u64, out_buf: *mut u8, buf_len: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                Default::default()
            }
        };
        let Some(name) = with_window_state_by_id(window_id, |state| state.monitor.clone()) else {
            return i32::MIN;
        };
        let name = name.unwrap_or_default();
        let required = name.len().min(i32::MAX as usize) as i32;
        if copy_exact(out, name.as_bytes()).is_complete() {
            required
        } else {
            -required
        }
    })
}

/// Move a window to the monitor the list names.
///
/// # Safety
///
/// `ptr` must point to `len` readable bytes unless `len` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_set_monitor_by_id(window_id: u64, ptr: *const u8, len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `ptr` as `len` readable UTF-8 bytes.
        let name = match unsafe { utf8(ptr, len) } {
            Ok(value) => value.to_owned(),
            Err(err) => return report("ptr", err),
        };
        write_window_command(WindowCommand::SetMonitor {
            id: acacia_core::engine::window_id_from_raw(window_id),
            name,
        })
    })
}

/// Write the video mode a window holds its monitor in and return 1, return 0
/// when it is not in exclusive fullscreen, or 255 when the window is unknown
/// or an output is null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_get_video_mode_by_id(
    window_id: u64,
    out_width: Out<'_, i32>,
    out_height: Out<'_, i32>,
    out_refresh_rate_millihertz: Out<'_, i32>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        if null_video_mode_output(&out_width, &out_height, &out_refresh_rate_millihertz) {
            return FFI_ERROR_BOOL;
        }
        match with_window_state_by_id(window_id, |state| state.video_mode) {
            Some(Some(mode)) => {
                write_video_mode(mode, out_width, out_height, out_refresh_rate_millihertz);
                1
            }
            Some(None) => 0,
            None => FFI_ERROR_BOOL,
        }
    })
}

/// Put a window in exclusive fullscreen, holding its monitor in the video
/// mode given.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_set_video_mode_by_id(
    window_id: u64,
    width: i32,
    height: i32,
    refresh_rate_millihertz: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_window_command(WindowCommand::SetVideoMode {
            id: acacia_core::engine::window_id_from_raw(window_id),
            mode: VideoMode {
                width: from_i32(width),
                height: from_i32(height),
                refresh_rate_millihertz: from_i32(refresh_rate_millihertz),
            },
        })
    })
}
