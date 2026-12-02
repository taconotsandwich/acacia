use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

#[cfg(feature = "profiler")]
struct EnabledProfilerGuard(bool);

#[cfg(feature = "profiler")]
impl EnabledProfilerGuard {
    fn new() -> Self {
        let prev = acacia_profiler::scope::is_enabled();
        acacia_profiler::scope::reset_thread_state();
        acacia_profiler::scope::set_enabled(true);
        Self(prev)
    }
}

#[cfg(feature = "profiler")]
impl Drop for EnabledProfilerGuard {
    fn drop(&mut self) {
        acacia_profiler::scope::reset_thread_state();
        acacia_profiler::scope::set_enabled(self.0);
    }
}

#[test]
fn begin_end_scope_returns_ok() {
    let name = b"test_scope";
    // SAFETY: `name` is the static literal `b"test_scope"`, so its pointer covers the `name.len()`
    // bytes passed.
    let status = unsafe { acacia_profiler_begin_scope(name.as_ptr(), name.len() as u32) };
    assert_eq!(status, StatusCode::Ok);

    let status = acacia_profiler_end_scope();
    assert_eq!(status, StatusCode::Ok);
}

#[test]
fn begin_scope_null_ptr_returns_invalid() {
    // SAFETY: `name_len` is 0, so `utf8` does not dereference null before returning empty string.
    let status = unsafe { acacia_profiler_begin_scope(std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "profiler scope name must not be empty");
}

#[test]
fn begin_scope_null_ptr_with_length_names_the_pointer() {
    // SAFETY: `utf8` calls `checked_len` and refuses null with nonzero length before reading.
    let status = unsafe { acacia_profiler_begin_scope(std::ptr::null(), 4) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: null pointer with length 4");
}

#[test]
fn begin_scope_empty_name_returns_invalid() {
    // SAFETY: `b""` is a valid non-null 0-byte slice.
    let status = unsafe { acacia_profiler_begin_scope(b"".as_ptr(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn begin_scope_invalid_utf8_returns_invalid() {
    let bad = [0xFF, 0xFE, 0xFD];
    // SAFETY: `bad` is a valid 3-byte slice matching `bad.len()`.
    let status = unsafe { acacia_profiler_begin_scope(bad.as_ptr(), bad.len() as u32) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: invalid UTF-8 at byte 0");
}

#[test]
fn begin_scope_blank_name_returns_invalid() {
    let name = b"  ";
    // SAFETY: `name` is a valid 2-byte literal matching `name.len()`.
    let status = unsafe { acacia_profiler_begin_scope(name.as_ptr(), name.len() as u32) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "profiler scope name must not be empty");
}

#[test]
fn end_scope_without_begin_returns_ok() {
    let status = acacia_profiler_end_scope();
    assert_eq!(status, StatusCode::Ok);
}

#[test]
fn counter_and_gauge_validate_names_and_return_ok() {
    let bad = b"  ";
    // SAFETY: `bad` is a valid 2-byte slice matching `bad.len()`.
    let counter_status = unsafe { acacia_profiler_counter(bad.as_ptr(), bad.len() as u32, 1) };
    assert_eq!(counter_status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "profiler counter name must not be empty");

    // SAFETY: `bad` is a valid 2-byte slice matching `bad.len()`.
    let gauge_status = unsafe { acacia_profiler_gauge(bad.as_ptr(), bad.len() as u32, 1.0) };
    assert_eq!(gauge_status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "profiler gauge name must not be empty");

    let counter = b"calls";
    let gauge = b"fps";
    // SAFETY: both slices cover their exact passed lengths.
    unsafe {
        assert_eq!(
            acacia_profiler_counter(counter.as_ptr(), counter.len() as u32, -2),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_profiler_gauge(gauge.as_ptr(), gauge.len() as u32, 60.0),
            StatusCode::Ok
        );
    }
}

#[cfg(feature = "profiler")]
#[test]
fn exports_record_scopes_counters_and_gauges_when_enabled() {
    let _guard = EnabledProfilerGuard::new();
    let scope = b"ffi_scope";
    let counter = b"ffi_counter";
    let gauge = b"ffi_gauge";

    // SAFETY: static byte slices match passed lengths.
    unsafe {
        assert_eq!(
            acacia_profiler_begin_scope(scope.as_ptr(), scope.len() as u32),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_profiler_counter(counter.as_ptr(), counter.len() as u32, 5),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_profiler_counter(counter.as_ptr(), counter.len() as u32, -2),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_profiler_gauge(gauge.as_ptr(), gauge.len() as u32, 12.5),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_profiler_gauge(gauge.as_ptr(), gauge.len() as u32, f64::NAN),
            StatusCode::Ok
        );
    }
    assert_eq!(acacia_profiler_end_scope(), StatusCode::Ok);

    let samples = acacia_profiler::scope::take_thread_samples();
    assert!(samples.spans.iter().any(|s| s.name == "ffi_scope"));
    assert_eq!(
        samples.counters,
        vec![acacia_profiler::CounterRecord {
            name: "ffi_counter".to_string(),
            value: 3,
        }]
    );
    assert_eq!(
        samples.gauges,
        vec![acacia_profiler::GaugeRecord {
            name: "ffi_gauge".to_string(),
            value: 12.5,
        }]
    );
}
