use std::panic;

use acacia_scripting_core::abi::utf8;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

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
pub unsafe extern "C" fn acacia_profiler_begin_scope(
    name_ptr: *const u8,
    name_len: u32,
) -> StatusCode {
    // SAFETY: C# passes `name_ptr` as `name_len` readable bytes.
    let name = match unsafe { utf8(name_ptr, name_len) } {
        Ok(name) => name,
        Err(err) => return report("name_ptr", err),
    };
    if name.trim().is_empty() {
        set_last_error("profiler scope name must not be empty");
        return StatusCode::InvalidArgument;
    }
    let result = panic::catch_unwind(|| {
        acacia_profiler::begin(name);
        StatusCode::Ok
    });
    match result {
        Ok(status) => status,
        Err(_) => StatusCode::InternalError,
    }
}

/// End the most recent profiling scope from C#.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_profiler_end_scope() -> StatusCode {
    let result = panic::catch_unwind(|| {
        acacia_profiler::end();
        StatusCode::Ok
    });
    match result {
        Ok(status) => status,
        Err(_) => StatusCode::InternalError,
    }
}

#[cfg(test)]
#[path = "../tests/ffi/profiler/mod.rs"]
mod tests;
