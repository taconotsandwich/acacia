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
