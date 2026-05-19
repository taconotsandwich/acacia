use std::panic;

use acacia_scripting_core::StatusCode;

/// Read a UTF-8 string from a pointer+length pair. Returns empty string for
/// null pointers or invalid UTF-8.
unsafe fn read_str<'a>(ptr: *const u8, len: u32) -> &'a str {
    if ptr.is_null() || len == 0 {
        return "";
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    std::str::from_utf8(bytes).unwrap_or("")
}

/// Begin a named profiling scope from C#.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes, or be null with
/// length 0.
#[no_mangle]
pub unsafe extern "C" fn acacia_profiler_begin_scope(
    name_ptr: *const u8,
    name_len: u32,
) -> StatusCode {
    let result = panic::catch_unwind(|| {
        let name = unsafe { read_str(name_ptr, name_len) };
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
    fn begin_scope_null_ptr_returns_ok() {
        let status = unsafe { acacia_profiler_begin_scope(std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::Ok);

        // Clean up the empty-named scope.
        acacia_profiler_end_scope();
    }

    #[test]
    fn begin_scope_invalid_utf8_returns_ok() {
        let bad = [0xFF, 0xFE, 0xFD];
        let status = unsafe { acacia_profiler_begin_scope(bad.as_ptr(), bad.len() as u32) };
        assert_eq!(status, StatusCode::Ok);

        acacia_profiler_end_scope();
    }

    #[test]
    fn end_scope_without_begin_returns_ok() {
        // Imbalanced end should not panic (profiler handles it gracefully).
        let status = acacia_profiler_end_scope();
        assert_eq!(status, StatusCode::Ok);
    }
}
