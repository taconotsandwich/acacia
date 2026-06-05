use std::panic;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

/// Read a required UTF-8 name from a pointer+length pair.
unsafe fn read_required_str<'a>(ptr: *const u8, len: u32) -> Result<&'a str, StatusCode> {
    if ptr.is_null() {
        set_last_error("profiler scope name pointer must not be null");
        return Err(StatusCode::InvalidArgument);
    }
    if len == 0 {
        set_last_error("profiler scope name must not be empty");
        return Err(StatusCode::InvalidArgument);
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    let name = match std::str::from_utf8(bytes) {
        Ok(value) => value,
        Err(_) => {
            set_last_error("profiler scope name must be valid UTF-8");
            return Err(StatusCode::InvalidArgument);
        }
    };
    if name.trim().is_empty() {
        set_last_error("profiler scope name must not be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(name)
}

/// Begin a named profiling scope from C#.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_profiler_begin_scope(
    name_ptr: *const u8,
    name_len: u32,
) -> StatusCode {
    let result = panic::catch_unwind(|| {
        let name = match unsafe { read_required_str(name_ptr, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        acacia_profiler::begin(name);
        StatusCode::Ok
    });
    match result {
        Ok(status) => status,
        Err(_) => StatusCode::InternalError,
    }
}

/// End the most recent profiling scope from C#.
#[no_mangle]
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
mod tests {
    use super::*;

    #[test]
    fn begin_end_scope_returns_ok() {
        let name = b"test_scope";
        let status = unsafe { acacia_profiler_begin_scope(name.as_ptr(), name.len() as u32) };
        assert_eq!(status, StatusCode::Ok);

        let status = acacia_profiler_end_scope();
        assert_eq!(status, StatusCode::Ok);
    }

    #[test]
    fn begin_scope_null_ptr_returns_invalid() {
        let status = unsafe { acacia_profiler_begin_scope(std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn begin_scope_empty_name_returns_invalid() {
        let status = unsafe { acacia_profiler_begin_scope(b"".as_ptr(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn begin_scope_invalid_utf8_returns_invalid() {
        let bad = [0xFF, 0xFE, 0xFD];
        let status = unsafe { acacia_profiler_begin_scope(bad.as_ptr(), bad.len() as u32) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn end_scope_without_begin_returns_ok() {
        // Imbalanced end should not panic (profiler handles it gracefully).
        let status = acacia_profiler_end_scope();
        assert_eq!(status, StatusCode::Ok);
    }
}
