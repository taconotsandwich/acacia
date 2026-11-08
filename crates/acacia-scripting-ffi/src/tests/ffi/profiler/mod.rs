use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

#[test]
fn begin_end_scope_returns_ok() {
    let name = b"test_scope";
    // SAFETY: `name` is the static literal `b"test_scope"`, so its pointer covers the `name.len()`
    // (10) bytes passed, and `acacia_profiler::begin` copies the name instead of keeping the
    // pointer.
    let status = unsafe { acacia_profiler_begin_scope(name.as_ptr(), name.len() as u32) };
    assert_eq!(status, StatusCode::Ok);

    let status = acacia_profiler_end_scope();
    assert_eq!(status, StatusCode::Ok);
}

#[test]
fn begin_scope_null_ptr_returns_invalid() {
    // SAFETY: the contract does not mention null, but `name_len` is 0 and `utf8` returns the empty
    // string for a zero length without touching the pointer; the export then refuses the empty
    // name.
    let status = unsafe { acacia_profiler_begin_scope(std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "profiler scope name must not be empty");
}

#[test]
fn begin_scope_null_ptr_with_length_names_the_pointer() {
    // SAFETY: null with length 4 does not meet the contract that `name_ptr` points to `name_len`
    // bytes, but `utf8` calls `checked_len`, which returns `ArgError::Null` before any read.
    let status = unsafe { acacia_profiler_begin_scope(std::ptr::null(), 4) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: null pointer with length 4");
}

#[test]
fn begin_scope_empty_name_returns_invalid() {
    // SAFETY: `b""` is a static empty literal, whose non-null, aligned pointer covers the zero
    // bytes passed.
    let status = unsafe { acacia_profiler_begin_scope(b"".as_ptr(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn begin_scope_invalid_utf8_returns_invalid() {
    let bad = [0xFF, 0xFE, 0xFD];
    // SAFETY: `bad` is a live 3-byte `u8` array and `bad.len()` is passed, so the export reads
    // exactly those bytes before refusing the invalid UTF-8.
    let status = unsafe { acacia_profiler_begin_scope(bad.as_ptr(), bad.len() as u32) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: invalid UTF-8 at byte 0");
}

#[test]
fn begin_scope_blank_name_returns_invalid() {
    let name = b"  ";
    // SAFETY: `name` is the static 2-byte literal `b"  "` and its length is passed, so `name_ptr`
    // points to `name_len` bytes.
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
