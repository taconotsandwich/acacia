use core::ffi::{CStr, c_char, c_void};
use core::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

use super::*;

static BEGIN_CALLS: AtomicUsize = AtomicUsize::new(0);
static END_CALLS: AtomicUsize = AtomicUsize::new(0);
static COUNTER_SUM: AtomicI64 = AtomicI64::new(0);
static GAUGE_CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn test_begin_scope(_name: *const c_char) {
    BEGIN_CALLS.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn test_end_scope() {
    END_CALLS.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn test_counter(_name: *const c_char, delta: i64) {
    COUNTER_SUM.fetch_add(delta, Ordering::Relaxed);
}

unsafe extern "C" fn test_gauge(_name: *const c_char, _value: f64) {
    GAUGE_CALLS.fetch_add(1, Ordering::Relaxed);
}

static TEST_PROFILER: ProfilerService = ProfilerService {
    begin_scope: test_begin_scope,
    end_scope: test_end_scope,
    counter: test_counter,
    gauge: test_gauge,
};

unsafe extern "C" fn test_get_service(name: *const c_char, version: u32) -> *const c_void {
    if name.is_null() {
        return core::ptr::null();
    }
    // SAFETY: `connect_host` passes `PROFILER_SERVICE.as_ptr()`, a static NUL-terminated C string.
    let requested = unsafe { CStr::from_ptr(name) };
    if requested == PROFILER_SERVICE && version == PROFILER_SERVICE_VERSION {
        core::ptr::from_ref(&TEST_PROFILER).cast()
    } else {
        core::ptr::null()
    }
}

unsafe extern "C" fn noop_set_error(_message: *const c_char) {}

static TEST_HOST: PluginHost = PluginHost {
    struct_size: core::mem::size_of::<PluginHost>() as u32,
    abi_version: crate::abi::PLUGIN_ABI,
    get_service: test_get_service,
    set_error: noop_set_error,
};

#[test]
fn profiler_forwarding_and_c_str_handling() {
    assert!(!is_connected());
    assert!(!begin_scope("disconnected"));
    assert!(!end_scope());
    assert!(!counter("disconnected", 5));
    assert!(!gauge("disconnected", 1.0));

    let long_name = "x".repeat(160);
    with_c_str(&long_name, |ptr| {
        // SAFETY: `with_c_str` passes a valid NUL-terminated C string for the callback duration.
        let read = unsafe { CStr::from_ptr(ptr) }.to_str().expect("valid UTF-8");
        assert_eq!(read, long_name);
    });
    with_c_str("ab\0cd", |ptr| {
        // SAFETY: `with_c_str` passes a valid NUL-terminated C string for the callback duration.
        let read = unsafe { CStr::from_ptr(ptr) }.to_str().expect("valid UTF-8");
        assert_eq!(read, "abcd");
    });

    connect_host(&TEST_HOST);
    assert!(is_connected());
    assert!(begin_scope("frame"));
    assert!(end_scope());
    assert!(counter("draws", -7));
    assert!(gauge("fps", 60.0));
    assert_eq!(BEGIN_CALLS.load(Ordering::Relaxed), 1);
    assert_eq!(END_CALLS.load(Ordering::Relaxed), 1);
    assert_eq!(COUNTER_SUM.load(Ordering::Relaxed), -7);
    assert_eq!(GAUGE_CALLS.load(Ordering::Relaxed), 1);
}
