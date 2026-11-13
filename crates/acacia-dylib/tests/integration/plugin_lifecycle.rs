use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use acacia_dylib::{DylibError, FunctionRegistry, PLUGIN_LOAD_FAILED, PluginFault};

use crate::lock_phase_gate;
use crate::support::build_fixture;

/// Layout shared with the `lifecycle-plugin` fixture, which looks it up as the
/// `acacia.test_lifecycle` service at version 1.
#[repr(C)]
struct Control {
    /// How the fixture's next `load` behaves: [`LOAD`], [`REFUSE`] or [`PANIC`].
    load_mode: AtomicU32,
    /// Set by the fixture's `unload`.
    unloaded: AtomicBool,
}

const LOAD: u32 = 0;
const REFUSE: u32 = 1;
const PANIC: u32 = 2;

static CONTROL: Control = Control {
    load_mode: AtomicU32::new(LOAD),
    unloaded: AtomicBool::new(false),
};

/// Every image of the fixture shares [`CONTROL`]. The phase gate keeps other
/// tests out while one drives it.
struct LifecycleFixture {
    dylib: PathBuf,
    _directory: tempfile::TempDir,
    _gate: MutexGuard<'static, ()>,
}

impl LifecycleFixture {
    fn new() -> Self {
        let gate = lock_phase_gate();
        CONTROL.load_mode.store(LOAD, Ordering::Relaxed);
        CONTROL.unloaded.store(false, Ordering::Relaxed);
        acacia_dylib::register_service(c"acacia.test_lifecycle", 1, &CONTROL);
        // A copy per test: a leaked image stays mapped, and opening its file again
        // would hand back that image with its state.
        let directory = tempfile::tempdir().expect("create temporary directory");
        let dylib = directory
            .path()
            .join(acacia_dylib::dylib_filename("lifecycle-plugin"));
        std::fs::copy(build_fixture("lifecycle-plugin"), &dylib).expect("copy the fixture plugin");
        Self {
            dylib,
            _directory: directory,
            _gate: gate,
        }
    }

    /// Choose how the fixture's next `load` behaves.
    fn set_load_mode(&self, mode: u32) {
        CONTROL.load_mode.store(mode, Ordering::Relaxed);
    }

    /// Whether an image of the fixture has run its `unload`.
    fn unloaded(&self) -> bool {
        CONTROL.unloaded.load(Ordering::Relaxed)
    }
}

#[test]
fn load_runs_once_and_unload_waits_for_the_last_handle() {
    let fixture = LifecycleFixture::new();
    #[cfg(any(target_os = "macos", windows))]
    assert!(!image_is_loaded(&fixture.dylib));
    let mut registry = FunctionRegistry::new();
    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    let library = unsafe { registry.load(&fixture.dylib) }.expect("load should succeed");

    // SAFETY: the fixture exports this with exactly this signature.
    let load_calls = unsafe {
        registry
            .symbol_value::<extern "C" fn() -> i32>(
                "lifecycle_plugin",
                b"lifecycle_plugin_load_calls\0",
            )
            .unwrap()
            .unwrap()
    };
    assert_eq!(load_calls(), 1);

    registry.unload("lifecycle_plugin").unwrap();
    assert_eq!(load_calls(), 1, "an importer can still reach this image");
    assert!(
        !fixture.unloaded(),
        "unload must wait while a handle can still call into the plugin"
    );

    drop(library);
    assert!(fixture.unloaded(), "the last handle should run unload");
    // dyld never unmaps an image that has thread-local variables, and a Rust
    // plugin has some from the standard library. So `unload` runs, and the
    // image stays mapped until the process exits.
    #[cfg(target_os = "macos")]
    assert!(
        image_is_loaded(&fixture.dylib),
        "dyld unmapped a Rust plugin"
    );
    // Windows unmaps it, which lets a rebuild replace the file.
    #[cfg(windows)]
    assert!(
        !image_is_loaded(&fixture.dylib),
        "the last handle left the plugin mapped"
    );
}

/// Whether this process still has the image at `path` loaded.
#[cfg(windows)]
fn image_is_loaded(path: &std::path::Path) -> bool {
    // `GetModuleHandleExW` only finds an image already loaded, and dropping the
    // reference it takes gives it back.
    libloading::os::windows::Library::open_already_loaded(path).is_ok()
}

/// Whether this process still has the image at `path` loaded.
#[cfg(target_os = "macos")]
fn image_is_loaded(path: &std::path::Path) -> bool {
    /// `RTLD_NOLOAD` in macOS's `<dlfcn.h>`.
    const RTLD_NOLOAD: core::ffi::c_int = 0x10;
    // SAFETY: with `RTLD_NOLOAD`, `dlopen` loads nothing: it only takes another
    // reference to an image already loaded, whose initializers have run, and
    // dropping the result gives that reference back.
    unsafe {
        libloading::os::unix::Library::open(
            Some(path),
            RTLD_NOLOAD | libloading::os::unix::RTLD_LAZY,
        )
    }
    .is_ok()
}

#[test]
fn leaked_libraries_never_unload() {
    let fixture = LifecycleFixture::new();
    let mut registry = FunctionRegistry::new();
    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    drop(unsafe { registry.load(&fixture.dylib) }.expect("load should succeed"));

    assert!(registry.leak_library("lifecycle_plugin"));
    drop(registry);

    assert!(!fixture.unloaded());
}

#[test]
fn services_are_found_by_name_and_version() {
    static VALUE: i32 = 73;
    acacia_dylib::register_service(c"acacia.test_value", 1, &VALUE);

    let fixture = LifecycleFixture::new();
    let mut registry = FunctionRegistry::new();
    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    let _library = unsafe { registry.load(&fixture.dylib) }.expect("load should succeed");

    // SAFETY: the fixture exports these with exactly these signatures.
    unsafe {
        let value = registry
            .symbol_value::<extern "C" fn() -> i32>(
                "lifecycle_plugin",
                b"lifecycle_plugin_service_value\0",
            )
            .unwrap()
            .unwrap();
        assert_eq!(value(), 73);
        let wrong_version = registry
            .symbol_value::<extern "C" fn() -> bool>(
                "lifecycle_plugin",
                b"lifecycle_plugin_wrong_version_found\0",
            )
            .unwrap()
            .unwrap();
        assert!(!wrong_version(), "another version is another service");
    }
}

#[test]
fn a_plugin_logs_through_the_host() {
    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let fixture = LifecycleFixture::new();
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let mut registry = FunctionRegistry::new();

    let _library = tracing::subscriber::with_default(subscriber, || {
        // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted
        // `export_plugin!` code.
        unsafe { registry.load(&fixture.dylib) }.expect("load should succeed")
    });

    let output = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(
        output.contains("WARN") && output.contains("lifecycle-plugin logged in load"),
        "the plugin's message and level should reach the host's log: {output:?}"
    );
}

#[test]
fn a_loaded_plugins_exports_can_be_found_by_name_until_it_unloads() {
    const EXPORT: &str = "lifecycle_plugin_load_calls";

    let fixture = LifecycleFixture::new();
    let mut registry = FunctionRegistry::new();
    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    let library = unsafe { registry.load(&fixture.dylib) }.expect("load should succeed");

    let address = acacia_dylib::find_export("lifecycle_plugin", EXPORT)
        .unwrap()
        .address as *const ();
    // SAFETY: the fixture exports this with exactly this signature.
    let load_calls = unsafe { std::mem::transmute::<*const (), extern "C" fn() -> i32>(address) };
    assert_eq!(load_calls(), 1);
    assert!(acacia_dylib::find_export("lifecycle_plugin", "no_such_export").is_none());
    assert!(
        matches!(
            acacia_dylib::plugin_function("lifecycle_plugin", EXPORT, "i32()"),
            Err(acacia_dylib::PluginFunctionError::Unsigned { .. })
        ),
        "generated bindings refuse an export listed without a signature"
    );

    registry.unload("lifecycle_plugin").unwrap();
    drop(library);
    let missing = acacia_dylib::plugin_function("lifecycle_plugin", EXPORT, "i32()").unwrap_err();
    assert!(matches!(
        missing,
        acacia_dylib::PluginFunctionError::Missing { .. }
    ));
    assert!(missing.to_string().contains(EXPORT));
}

#[test]
#[cfg(feature = "hot-reload")]
fn a_reload_leaves_the_new_images_exports_published() {
    const EXPORT: &str = "lifecycle_plugin_load_calls";

    let fixture = LifecycleFixture::new();
    let mut registry = FunctionRegistry::new();
    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    drop(unsafe { registry.load(&fixture.dylib) }.expect("load should succeed"));
    let before = acacia_dylib::find_export("lifecycle_plugin", EXPORT).unwrap();

    // SAFETY: as above.
    drop(
        unsafe { registry.reload("lifecycle_plugin", &fixture.dylib) }
            .expect("reload should succeed"),
    );

    let after = acacia_dylib::find_export("lifecycle_plugin", EXPORT)
        .expect("retiring the old image must not remove the new one's exports");
    assert_ne!(before.address, after.address);
}

#[test]
fn a_refused_load_names_the_plugin_and_gets_no_unload() {
    let fixture = LifecycleFixture::new();
    fixture.set_load_mode(REFUSE);
    let mut registry = FunctionRegistry::new();

    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    let err = unsafe { registry.load(&fixture.dylib) }.expect_err("a refused load should fail");

    let message = err.to_string();
    assert!(
        matches!(
            err,
            DylibError::Plugin(PluginFault::LoadFailed {
                ref library,
                status: PLUGIN_LOAD_FAILED,
                ref message,
            }) if library == "lifecycle_plugin" && message == "lifecycle-plugin refuses to load"
        ),
        "expected LoadFailed, got: {err:?}",
    );
    assert!(message.contains("lifecycle_plugin") && message.contains("refuses to load"));
    assert!(!registry.is_loaded("lifecycle_plugin"));
    assert!(!fixture.unloaded());
}

#[test]
fn a_panic_in_load_refuses_the_plugin_instead_of_crossing_the_boundary() {
    let fixture = LifecycleFixture::new();
    fixture.set_load_mode(PANIC);
    let mut registry = FunctionRegistry::new();

    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    let err = unsafe { registry.load(&fixture.dylib) }.expect_err("a panicking load should fail");

    assert!(
        matches!(
            err,
            DylibError::Plugin(PluginFault::LoadFailed { ref message, .. })
                if message.contains("lifecycle-plugin panics in load")
        ),
        "expected LoadFailed with the panic message, got: {err:?}",
    );
    assert!(!registry.is_loaded("lifecycle_plugin"));
}

#[test]
#[cfg(feature = "hot-reload")]
fn reload_loads_the_new_image_then_unloads_the_old_one() {
    let fixture = LifecycleFixture::new();
    let mut registry = FunctionRegistry::new();
    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    drop(unsafe { registry.load(&fixture.dylib) }.expect("load should succeed"));

    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    drop(
        unsafe { registry.reload("lifecycle_plugin", &fixture.dylib) }
            .expect("reload should succeed"),
    );

    assert!(fixture.unloaded(), "the old image should have unloaded");
    assert!(registry.is_loaded("lifecycle_plugin"));
    // SAFETY: the fixture exports this with exactly this signature.
    let load_calls = unsafe {
        registry
            .symbol_value::<extern "C" fn() -> i32>(
                "lifecycle_plugin",
                b"lifecycle_plugin_load_calls\0",
            )
            .unwrap()
            .unwrap()
    };
    assert_eq!(load_calls(), 1, "the new image has its own state");
}

#[test]
#[cfg(feature = "hot-reload")]
fn a_refused_reload_keeps_the_old_image_running() {
    let fixture = LifecycleFixture::new();
    let mut registry = FunctionRegistry::new();
    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    drop(unsafe { registry.load(&fixture.dylib) }.expect("load should succeed"));

    fixture.set_load_mode(REFUSE);
    // SAFETY: `fixture.dylib` is a fixture this workspace built from trusted `export_plugin!` code.
    let err = unsafe { registry.reload("lifecycle_plugin", &fixture.dylib) }
        .expect_err("a refused reload should fail");

    assert!(
        matches!(err, DylibError::Plugin(PluginFault::LoadFailed { .. })),
        "expected LoadFailed, got: {err:?}",
    );
    assert!(registry.is_loaded("lifecycle_plugin"));
    assert!(!fixture.unloaded(), "the old image must stay loaded");
}
