//! A plugin whose `load` and `unload` report what happened. Nothing can call the
//! plugin before `load` or after `unload`, so the test offers a control table as
//! a service: `load` reads how to behave from it and keeps it, and `unload` marks
//! it.

use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, Ordering};

use acacia_dylib::{export_plugin, LogService, PluginHost, LOG_SERVICE, LOG_SERVICE_VERSION, LOG_WARN};

/// Layout shared with `plugin_lifecycle.rs`, offered as the
/// `acacia.test_lifecycle` service at version 1.
#[repr(C)]
struct Control {
    load_mode: AtomicU32,
    unloaded: AtomicBool,
}

const REFUSE: u32 = 1;
const PANIC: u32 = 2;

static CONTROL: AtomicPtr<Control> = AtomicPtr::new(ptr::null_mut());
static LOAD_CALLS: AtomicI32 = AtomicI32::new(0);
static SERVICE_VALUE: AtomicI32 = AtomicI32::new(0);
static WRONG_VERSION_FOUND: AtomicBool = AtomicBool::new(false);

/// The test's control table, if it offered one.
fn control() -> Option<&'static Control> {
    // SAFETY: `on_load` stores null or what the host offers as
    // `acacia.test_lifecycle` version 1, which the test registers as a `'static`
    // `Control`.
    unsafe { CONTROL.load(Ordering::Relaxed).as_ref() }
}

fn on_load(host: &PluginHost) -> Result<(), String> {
    // SAFETY: `get_service` is the host's own function, and the name is a
    // NUL-terminated literal.
    let table = unsafe { (host.get_service)(c"acacia.test_lifecycle".as_ptr(), 1) };
    CONTROL.store(table.cast::<Control>().cast_mut(), Ordering::Relaxed);
    match control().map(|control| control.load_mode.load(Ordering::Relaxed)) {
        Some(REFUSE) => return Err("lifecycle-plugin refuses to load".to_owned()),
        Some(PANIC) => panic!("lifecycle-plugin panics in load"),
        _ => {}
    }
    LOAD_CALLS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: as above, with a NUL-terminated name.
    let log = unsafe { (host.get_service)(LOG_SERVICE.as_ptr(), LOG_SERVICE_VERSION) }.cast::<LogService>();
    // SAFETY: every host offers a `'static` `LogService` as `acacia.log`.
    let log = unsafe { log.as_ref() }.ok_or("the host has no log service")?;
    // SAFETY: `write` is the host's own function, and the message is a
    // NUL-terminated literal.
    unsafe { (log.write)(LOG_WARN, c"lifecycle-plugin logged in load".as_ptr()) };
    let name = c"acacia.test_value".as_ptr();
    // SAFETY: as above, with a NUL-terminated name.
    let table = unsafe { (host.get_service)(name, 1) }.cast::<i32>();
    if !table.is_null() {
        // SAFETY: the test registers a `'static` `i32` under this name and version.
        SERVICE_VALUE.store(unsafe { *table }, Ordering::Relaxed);
    }
    // SAFETY: as above, with a NUL-terminated name.
    let wrong_version = unsafe { (host.get_service)(name, 2) };
    WRONG_VERSION_FOUND.store(!wrong_version.is_null(), Ordering::Relaxed);
    Ok(())
}

fn on_unload() {
    if let Some(control) = control() {
        control.unloaded.store(true, Ordering::Relaxed);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lifecycle_plugin_load_calls() -> i32 {
    LOAD_CALLS.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
pub extern "C" fn lifecycle_plugin_service_value() -> i32 {
    SERVICE_VALUE.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
pub extern "C" fn lifecycle_plugin_wrong_version_found() -> bool {
    WRONG_VERSION_FOUND.load(Ordering::Relaxed)
}

export_plugin! {
    name: "lifecycle_plugin",
    version: "0.1.0",
    exports: [
        lifecycle_plugin_load_calls,
        lifecycle_plugin_service_value,
        lifecycle_plugin_wrong_version_found,
    ],
    load: on_load,
    unload: on_unload,
}
