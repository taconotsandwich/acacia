use alloc::string::ToString;

use acacia_app::{ClockError, Time};
use acacia_script_time::time::TimeSnapshot;

use crate::error_buffer::{report, set_last_error};
use crate::ffi::access;
use crate::ffi::clock::parse_clock_id;
use crate::status::StatusCode;
use crate::types::{FfiBool, FfiClockState};
use acacia_ffi_abi::{ArgError, Out};

fn read_time_snapshot<T>(read: impl FnOnce(&TimeSnapshot) -> T) -> T {
    let time = acacia_script_time::time::script_time_snapshot()
        .or_else(|| access::read_resource_optional::<Time, _>(TimeSnapshot::from_time).flatten())
        .unwrap_or_default();
    read(&time)
}

fn read_engine_or_snapshot<T>(
    from_snapshot: impl FnOnce(&TimeSnapshot) -> T,
    from_engine: impl FnOnce(&Time) -> T,
) -> T {
    if let Some(snapshot) = acacia_script_time::time::script_time_snapshot() {
        return from_snapshot(&snapshot);
    }
    if let Some(value) = access::read_resource_optional::<Time, _>(from_engine).flatten() {
        return value;
    }
    read_time_snapshot(from_snapshot)
}

fn map_clock_error(err: ClockError) -> StatusCode {
    set_last_error(&err.to_string());
    StatusCode::InvalidArgument
}

/// Get the elapsed time in seconds since engine start (`"game"` clock).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_elapsed() -> f64 {
    acacia_ffi_abi::guard(|| read_engine_or_snapshot(|time| time.elapsed, |time| time.elapsed_time()))
}

/// Get the unscaled elapsed time in seconds since engine start (`"real"` clock).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_unscaled_elapsed() -> f64 {
    acacia_ffi_abi::guard(|| read_engine_or_snapshot(|time| time.unscaled_elapsed, |time| time.unscaled_elapsed_time()))
}

/// Get the delta time for the current frame in seconds (`"game"` clock).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_delta_time() -> f32 {
    acacia_ffi_abi::guard(|| read_engine_or_snapshot(|time| time.delta_time, |time| time.delta_time()))
}

/// Get the unscaled delta time for the current frame in seconds (`"real"` clock).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_unscaled_delta_time() -> f32 {
    acacia_ffi_abi::guard(|| {
        read_engine_or_snapshot(|time| time.unscaled_delta_time, |time| time.unscaled_delta_time())
    })
}

/// Get the fixed delta time in seconds.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_fixed_delta_time() -> f32 {
    acacia_ffi_abi::guard(|| {
        if let Some(time) = acacia_script_time::time::script_time_snapshot() {
            return time.fixed_delta_time;
        }
        access::read_resource_optional::<acacia_ecs::FixedTimestep, _>(|fixed| fixed.fixed_delta_secs)
            .flatten()
            .unwrap_or_else(|| read_time_snapshot(|time| time.fixed_delta_time))
    })
}

/// Get the current frame count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_frame_count() -> u64 {
    acacia_ffi_abi::guard(|| read_engine_or_snapshot(|time| time.frame_count, |time| time.frame_count()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_fixed_elapsed() -> f64 {
    acacia_ffi_abi::guard(|| read_time_snapshot(|time| time.fixed_elapsed))
}

/// Get the current fixed iteration count. Zero means no fixed clock is installed
/// or no fixed iteration has begun.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_fixed_tick_count() -> u64 {
    acacia_ffi_abi::guard(fixed_tick_count)
}

/// The current fixed iteration count, as [`acacia_time_get_fixed_tick_count`]
/// reports it.
pub fn fixed_tick_count() -> u64 {
    if let Some(time) = acacia_script_time::time::script_time_snapshot() {
        return time.fixed_tick_count;
    }
    access::read_resource_optional::<acacia_ecs::FixedTimestep, _>(|fixed| fixed.tick_count)
        .flatten()
        .unwrap_or_else(|| read_time_snapshot(|time| time.fixed_tick_count))
}

/// Changes the snapshot of the managed phase running on this thread, if one
/// is: the getters read the change back at once, and the phase applies it to
/// `Time` when it finishes. Returns whether a phase was running.
fn set_phase_clock(change: impl FnOnce(&mut TimeSnapshot)) -> bool {
    let Some(mut time) = acacia_script_time::time::script_time_snapshot() else {
        return false;
    };
    change(&mut time);
    acacia_script_time::time::set_script_time_snapshot(time)
}

/// Get the current `"game"` clock time scale.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_scale() -> f32 {
    acacia_ffi_abi::guard(|| {
        if let Some(time) = acacia_script_time::time::script_time_snapshot() {
            return time.scale;
        }
        access::read_resource_optional::<Time, _>(|time| time.time_scale())
            .flatten()
            .unwrap_or(1.0)
    })
}

/// Set the `"game"` clock time scale. Set during a managed phase, it reads
/// back at once and applies to `Time` when the phase finishes, so the next
/// frame runs at it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_set_scale(scale: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !scale.is_finite() || scale < 0.0 {
            set_last_error("time scale must be finite and non-negative");
            return StatusCode::InvalidArgument;
        }
        if set_phase_clock(|time| time.scale = scale) {
            return StatusCode::Ok;
        }

        match access::write_resource::<Time, _>(|time| time.set_time_scale(scale)) {
            Ok(Ok(())) => StatusCode::Ok,
            Ok(Err(err)) => map_clock_error(err),
            Err(_) => {
                set_last_error("no world pointer or Time resource set");
                StatusCode::InternalError
            }
        }
    })
}

/// Get whether the `"game"` clock is paused.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_paused() -> bool {
    acacia_ffi_abi::guard(|| {
        if let Some(time) = acacia_script_time::time::script_time_snapshot() {
            return time.paused;
        }
        access::read_resource_optional::<Time, _>(|time| time.paused())
            .flatten()
            .unwrap_or(false)
    })
}

/// Pause or unpause the `"game"` clock. Set during a managed phase, it reads
/// back at once and applies to `Time` when the phase finishes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_set_paused(paused: FfiBool) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let paused = bool::from(paused);
        if set_phase_clock(|time| time.paused = paused) {
            return StatusCode::Ok;
        }
        match access::write_resource::<Time, _>(|time| time.set_paused(paused)) {
            Ok(()) => StatusCode::Ok,
            Err(_) => {
                set_last_error("no world pointer or Time resource set");
                StatusCode::InternalError
            }
        }
    })
}

/// Add a custom clock to the engine clock table.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_time_add_clock(name_ptr: *const u8, name_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes.
        let id = match unsafe { parse_clock_id(name_ptr, name_len) } {
            Ok(id) => id,
            Err(status) => return status,
        };
        match access::write_resource::<Time, _>(|time| time.add_clock(id)) {
            Ok(Ok(())) => StatusCode::Ok,
            Ok(Err(err)) => map_clock_error(err),
            Err(_) => {
                set_last_error("no world pointer or Time resource set");
                StatusCode::InternalError
            }
        }
    })
}

/// Remove a custom clock from the engine clock table.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_time_remove_clock(name_ptr: *const u8, name_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes.
        let id = match unsafe { parse_clock_id(name_ptr, name_len) } {
            Ok(id) => id,
            Err(status) => return status,
        };
        match access::write_resource::<Time, _>(|time| time.remove_clock(id)) {
            Ok(Ok(_)) => StatusCode::Ok,
            Ok(Err(err)) => map_clock_error(err),
            Err(_) => {
                set_last_error("no world pointer or Time resource set");
                StatusCode::InternalError
            }
        }
    })
}

/// Query whether a named clock exists in the engine clock table.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes and `out_exists` must
/// be writable.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_time_has_clock(
    name_ptr: *const u8,
    name_len: i32,
    mut out_exists: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_exists.is_null() {
            return report("out_exists", ArgError::Null { len: None });
        }
        out_exists.reborrow().write(0);
        // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes.
        let id = match unsafe { parse_clock_id(name_ptr, name_len) } {
            Ok(id) => id,
            Err(status) => return status,
        };
        match access::read_resource::<Time, _>(|time| time.has_clock(id)) {
            Ok(exists) => {
                out_exists.write(u8::from(exists));
                StatusCode::Ok
            }
            Err(_) => {
                set_last_error("no world pointer or Time resource set");
                StatusCode::InternalError
            }
        }
    })
}

/// Read a named clock's state from the engine clock table.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes and `out_state` must
/// be writable.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_time_get_clock(
    name_ptr: *const u8,
    name_len: i32,
    out_state: Out<'_, FfiClockState>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_state.is_null() {
            return report("out_state", ArgError::Null { len: None });
        }
        // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes.
        let id = match unsafe { parse_clock_id(name_ptr, name_len) } {
            Ok(id) => id,
            Err(status) => return status,
        };
        match access::read_resource::<Time, _>(|time| time.clock(id)) {
            Ok(Some(state)) => {
                out_state.write(FfiClockState {
                    scale: state.scale,
                    paused: u8::from(state.paused),
                    delta_secs: state.delta_time,
                    elapsed_secs: state.elapsed_time,
                });
                StatusCode::Ok
            }
            Ok(None) => map_clock_error(ClockError::NotFound(id)),
            Err(_) => {
                set_last_error("no world pointer or Time resource set");
                StatusCode::InternalError
            }
        }
    })
}

/// Set the scale multiplier of a named clock.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_time_set_clock_scale(name_ptr: *const u8, name_len: i32, scale: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes.
        let id = match unsafe { parse_clock_id(name_ptr, name_len) } {
            Ok(id) => id,
            Err(status) => return status,
        };
        if !scale.is_finite() || scale < 0.0 {
            return map_clock_error(ClockError::InvalidScale(scale));
        }
        match access::write_resource::<Time, _>(|time| time.set_clock_scale(id, scale)) {
            Ok(Ok(())) => StatusCode::Ok,
            Ok(Err(err)) => map_clock_error(err),
            Err(_) => {
                set_last_error("no world pointer or Time resource set");
                StatusCode::InternalError
            }
        }
    })
}

/// Pause or unpause a named clock.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_time_set_clock_paused(
    name_ptr: *const u8,
    name_len: i32,
    paused: FfiBool,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes.
        let id = match unsafe { parse_clock_id(name_ptr, name_len) } {
            Ok(id) => id,
            Err(status) => return status,
        };
        match access::write_resource::<Time, _>(|time| time.set_clock_paused(id, bool::from(paused))) {
            Ok(Ok(())) => StatusCode::Ok,
            Ok(Err(err)) => map_clock_error(err),
            Err(_) => {
                set_last_error("no world pointer or Time resource set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg(test)]
#[path = "../tests/ffi/time/mod.rs"]
mod tests;
