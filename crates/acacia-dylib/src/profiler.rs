use alloc::ffi::CString;
use alloc::string::String;
use core::ffi::c_char;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::abi::{PROFILER_SERVICE, PROFILER_SERVICE_VERSION, PluginHost, ProfilerService};

static HOST_PROFILER: AtomicPtr<ProfilerService> = AtomicPtr::new(core::ptr::null_mut());

/// Look up and retain the host's [`ProfilerService`] table during plugin load.
pub(crate) fn connect_host(host: &PluginHost) {
    // SAFETY: `get_service` is the host's own lookup function and
    // `PROFILER_SERVICE` is a valid NUL-terminated static C string.
    let table =
        unsafe { (host.get_service)(PROFILER_SERVICE.as_ptr(), PROFILER_SERVICE_VERSION) } as *mut ProfilerService;
    HOST_PROFILER.store(table, Ordering::Release);
}

/// Return whether this plugin is connected to a host [`ProfilerService`] service.
pub fn is_connected() -> bool {
    !HOST_PROFILER.load(Ordering::Acquire).is_null()
}

fn with_c_str(name: &str, f: impl FnOnce(*const c_char)) {
    const STACK_CAP: usize = 128;
    let bytes = name.as_bytes();
    if bytes.len() < STACK_CAP && !bytes.contains(&0) {
        let mut buf = [0u8; STACK_CAP];
        buf[..bytes.len()].copy_from_slice(bytes);
        f(buf.as_ptr().cast());
        return;
    }
    let mut owned = String::from(name);
    owned.retain(|c| c != '\0');
    let cstr = CString::new(owned).unwrap_or_default();
    f(cstr.as_ptr());
}

fn profiler_table() -> Option<&'static ProfilerService> {
    let ptr = HOST_PROFILER.load(Ordering::Acquire);
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `connect_host` stores only pointers returned by `host.get_service`
    // for `PROFILER_SERVICE`, which outlives loaded plugins.
    Some(unsafe { &*ptr })
}

/// Forward a scope begin to the host profiler service, if connected.
pub fn begin_scope(name: &str) -> bool {
    let Some(table) = profiler_table() else {
        return false;
    };
    with_c_str(name, |ptr| {
        // SAFETY: `table.begin_scope` expects a NUL-terminated C string.
        unsafe { (table.begin_scope)(ptr) };
    });
    true
}

/// Forward a scope end to the host profiler service, if connected.
pub fn end_scope() -> bool {
    let Some(table) = profiler_table() else {
        return false;
    };
    // SAFETY: `table.end_scope` ends the active scope on the calling thread.
    unsafe { (table.end_scope)() };
    true
}

/// Forward a signed delta counter sample to the host profiler service, if connected.
pub fn counter(name: &str, delta: i64) -> bool {
    let Some(table) = profiler_table() else {
        return false;
    };
    with_c_str(name, |ptr| {
        // SAFETY: `table.counter` expects a NUL-terminated C string.
        unsafe { (table.counter)(ptr, delta) };
    });
    true
}

/// Forward a finite gauge sample to the host profiler service, if connected.
pub fn gauge(name: &str, value: f64) -> bool {
    let Some(table) = profiler_table() else {
        return false;
    };
    with_c_str(name, |ptr| {
        // SAFETY: `table.gauge` expects a NUL-terminated C string.
        unsafe { (table.gauge)(ptr, value) };
    });
    true
}

#[cfg(all(test, feature = "std"))]
#[path = "tests/profiler/mod.rs"]
mod tests;
