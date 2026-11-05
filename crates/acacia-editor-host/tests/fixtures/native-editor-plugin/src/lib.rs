//! A plugin that tells the test that loaded it what happened, through a service the
//! test offers, because nothing can call the plugin before `load` or after `unload`.

use std::ffi::c_char;
use std::sync::atomic::{AtomicPtr, Ordering};

use acacia_dylib::{export_plugin, PluginHost};

/// The test's `acacia.test_probe` service.
#[repr(C)]
pub struct ProbeV1 {
    pub record: extern "C" fn(*const c_char),
    pub refuse_load: extern "C" fn() -> bool,
}

static PROBE: AtomicPtr<ProbeV1> = AtomicPtr::new(std::ptr::null_mut());

fn on_load(host: &PluginHost) -> Result<(), String> {
    // SAFETY: `get_service` is the host's own function, and the name is a
    // NUL-terminated literal.
    let table = unsafe { (host.get_service)(c"acacia.test_probe".as_ptr(), 1) }.cast::<ProbeV1>();
    // SAFETY: the test registers a `'static` `ProbeV1` as `acacia.test_probe`
    // version 1, and the host returns null for anything it does not offer.
    let probe = unsafe { table.as_ref() }.ok_or("the test offers no probe")?;
    if (probe.refuse_load)() {
        return Err("native-editor-plugin refuses to load".to_owned());
    }
    PROBE.store(table.cast_mut(), Ordering::Relaxed);
    (probe.record)(c"load".as_ptr());
    Ok(())
}

fn on_unload() {
    // SAFETY: `on_load` stores only the `'static` table the test offers.
    if let Some(probe) = unsafe { PROBE.load(Ordering::Relaxed).as_ref() } {
        (probe.record)(c"unload".as_ptr());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn native_editor_plugin_value() -> i32 {
    7
}

export_plugin! {
    name: "native_editor_plugin",
    version: "0.1.0",
    exports: [native_editor_plugin_value],
    load: on_load,
    unload: on_unload,
}
