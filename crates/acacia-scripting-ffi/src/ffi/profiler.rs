#[cfg(feature = "profiler")]
use std::panic;

use acacia_scripting_core::abi::utf8;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

unsafe fn validate_metric_name<'a>(name_ptr: *const u8, name_len: u32, kind: &str) -> Result<&'a str, StatusCode> {
    // SAFETY: callers guarantee `name_ptr` covers `name_len` readable bytes.
    let name = match unsafe { utf8(name_ptr, name_len) } {
        Ok(name) => name,
        Err(err) => return Err(report("name_ptr", err)),
    };
    if name.trim().is_empty() {
        set_last_error(&format!("profiler {kind} name must not be empty"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(name)
}

/// Begin a named profiling scope from C#.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` bytes.
///
/// A null `name_ptr` with a nonzero `name_len` is refused with the last error
/// set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_profiler_begin_scope(name_ptr: *const u8, name_len: u32) -> StatusCode {
    // SAFETY: C# passes `name_ptr` as `name_len` readable bytes.
    let name = match unsafe { validate_metric_name(name_ptr, name_len, "scope") } {
        Ok(name) => name,
        Err(status) => return status,
    };
    #[cfg(feature = "profiler")]
    {
        match panic::catch_unwind(|| {
            acacia_profiler::begin(name);
            StatusCode::Ok
        }) {
            Ok(status) => status,
            Err(_) => StatusCode::InternalError,
        }
    }
    #[cfg(not(feature = "profiler"))]
    {
        let _ = name;
        StatusCode::Ok
    }
}

/// End the most recent profiling scope from C#.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_profiler_end_scope() -> StatusCode {
    #[cfg(feature = "profiler")]
    {
        match panic::catch_unwind(|| {
            acacia_profiler::end();
            StatusCode::Ok
        }) {
            Ok(status) => status,
            Err(_) => StatusCode::InternalError,
        }
    }
    #[cfg(not(feature = "profiler"))]
    {
        StatusCode::Ok
    }
}

/// Add a signed delta to a named profiling counter from C#.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_profiler_counter(name_ptr: *const u8, name_len: u32, delta: i64) -> StatusCode {
    // SAFETY: C# passes `name_ptr` as `name_len` readable bytes.
    let name = match unsafe { validate_metric_name(name_ptr, name_len, "counter") } {
        Ok(name) => name,
        Err(status) => return status,
    };
    #[cfg(feature = "profiler")]
    {
        match panic::catch_unwind(|| {
            acacia_profiler::counter(name, delta);
            StatusCode::Ok
        }) {
            Ok(status) => status,
            Err(_) => StatusCode::InternalError,
        }
    }
    #[cfg(not(feature = "profiler"))]
    {
        let _ = (name, delta);
        StatusCode::Ok
    }
}

/// Set a named profiling gauge to a finite floating-point sample from C#.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_profiler_gauge(name_ptr: *const u8, name_len: u32, value: f64) -> StatusCode {
    // SAFETY: C# passes `name_ptr` as `name_len` readable bytes.
    let name = match unsafe { validate_metric_name(name_ptr, name_len, "gauge") } {
        Ok(name) => name,
        Err(status) => return status,
    };
    #[cfg(feature = "profiler")]
    {
        match panic::catch_unwind(|| {
            acacia_profiler::gauge(name, value);
            StatusCode::Ok
        }) {
            Ok(status) => status,
            Err(_) => StatusCode::InternalError,
        }
    }
    #[cfg(not(feature = "profiler"))]
    {
        let _ = (name, value);
        StatusCode::Ok
    }
}

#[cfg(test)]
#[path = "../tests/ffi/profiler/mod.rs"]
mod tests;
