use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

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
    assert_eq!(peek_last_error(), "profiler scope name must not be empty");
}

#[test]
fn begin_scope_null_ptr_with_length_names_the_pointer() {
    let status = unsafe { acacia_profiler_begin_scope(std::ptr::null(), 4) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: null pointer with length 4");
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
    assert_eq!(peek_last_error(), "name_ptr: invalid UTF-8 at byte 0");
}

#[test]
fn begin_scope_blank_name_returns_invalid() {
    let name = b"  ";
    let status = unsafe { acacia_profiler_begin_scope(name.as_ptr(), name.len() as u32) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "profiler scope name must not be empty");
}

#[test]
fn end_scope_without_begin_returns_ok() {
    // Imbalanced end should not panic (profiler handles it gracefully).
    let status = acacia_profiler_end_scope();
    assert_eq!(status, StatusCode::Ok);
}
