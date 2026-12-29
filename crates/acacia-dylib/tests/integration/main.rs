use std::sync::{Mutex, MutexGuard};

use acacia_dylib::{DylibError, FunctionRegistry, PluginExport, PluginInfo};

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod linked_plugins;
mod plugin_description;
mod plugin_lifecycle;
mod support;

use support::build_fixture;

static PHASE_GATE: Mutex<()> = Mutex::new(());

fn lock_phase_gate() -> MutexGuard<'static, ()> {
    PHASE_GATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn test_load_and_validate() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let library = unsafe { registry.load(&dylib_path) }.expect("load should succeed");
    let meta = library.metadata();

    assert_eq!(meta.name, "test_plugin");
    assert_eq!(meta.version, "0.1.0");

    let exports = registry.exports("test_plugin").expect("exports lookup should succeed");
    assert!(exports.iter().any(|i| i == "add"));
    assert!(exports.iter().any(|i| i == "get_value"));
    assert_eq!(exports.len(), 2);
}

#[test]
fn test_call_export() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");

    // SAFETY: `dylib_path` is the `test-plugin` fixture cdylib built from this workspace, whose
    // load runs only the Rust runtime's own setup; it exports `add` as
    // `extern "C" fn(a: i32, b: i32) -> i32`, matching the requested type, and the `Symbol`
    // borrows `lib`, so the call happens while the image is mapped.
    unsafe {
        let lib = libloading::Library::new(&dylib_path).expect("library should load");
        let add: libloading::Symbol<unsafe extern "C" fn(i32, i32) -> i32> =
            lib.get(b"add\0").expect("add symbol should exist");
        assert_eq!(add(2, 3), 5);
    }
}

#[test]
fn test_duplicate_name() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    unsafe { registry.load(&dylib_path) }.expect("first load should succeed");

    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let err = unsafe { registry.load(&dylib_path) }.expect_err("second load should fail with DuplicateName");

    assert!(
        matches!(err, DylibError::DuplicateName { .. }),
        "expected DuplicateName, got: {:?}",
        err,
    );
}

#[test]
fn test_unload() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    unsafe { registry.load(&dylib_path) }.expect("load should succeed");

    registry.unload("test_plugin").expect("unload should succeed");

    assert_eq!(registry.loaded_libraries().count(), 0);

    let err = registry
        .exports("test_plugin")
        .expect_err("exports after unload should fail");
    assert!(
        matches!(err, DylibError::NotLoaded { .. }),
        "expected NotLoaded, got: {:?}",
        err,
    );
}

#[test]
fn test_leak_library_keeps_code_resident_after_registry_drop() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    unsafe { registry.load(&dylib_path) }.expect("load should succeed");

    // Grab a raw function pointer into the library while it is loaded - this
    // stands in for the raw script thunk pointers a script host holds.
    // SAFETY: `add` is exported as `extern "C" fn(i32, i32) -> i32`.
    let add = unsafe {
        registry
            .symbol_value::<extern "C" fn(i32, i32) -> i32>("test_plugin", b"add\0")
            .expect("symbol lookup should not error")
            .expect("add symbol should be present")
    };

    // Leak the library out of the registry: it is detached but never dlclose'd.
    assert!(
        registry.leak_library("test_plugin"),
        "leak should report the library was present"
    );
    assert!(
        !registry.is_loaded("test_plugin"),
        "a leaked library must be gone from the registry"
    );
    assert_eq!(registry.loaded_libraries().count(), 0);
    let err = registry
        .exports("test_plugin")
        .expect_err("exports after leak should fail");
    assert!(
        matches!(err, DylibError::NotLoaded { .. }),
        "expected NotLoaded, got: {:?}",
        err,
    );
    // Leaking an absent library reports false rather than erroring.
    assert!(
        !registry.leak_library("test_plugin"),
        "leaking an absent library reports false"
    );

    // Drop the registry: because the library was leaked, its code stays mapped,
    // so the function pointer grabbed above is still safe to call. A `dlclose`
    // here would unmap the code and this call would fault - which is exactly the
    // dangling-thunk hazard `leak_library` exists to prevent.
    drop(registry);
    assert_eq!(
        add(2, 3),
        5,
        "leaked library code must remain callable after the registry is dropped"
    );
}

#[test]
#[cfg(feature = "hot-reload")]
fn test_reload() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    unsafe { registry.load(&dylib_path) }.expect("initial load should succeed");

    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let meta = unsafe { registry.reload("test_plugin", &dylib_path) }.expect("reload should succeed");

    assert_eq!(meta.metadata().name, "test_plugin");
    assert_eq!(meta.metadata().version, "0.1.0");
    assert_eq!(registry.loaded_libraries().count(), 1);
    let shadow_path = meta.loaded_image_path().to_path_buf();
    assert_ne!(shadow_path, dylib_path);
    assert!(shadow_path.exists(), "reload shadow image must exist while loaded");
    drop(meta);
    registry.unload("test_plugin").expect("unload should succeed");
    assert!(
        !shadow_path.exists(),
        "dropping reloaded LoadedLibrary must clean up shadow copy at {shadow_path:?}"
    );
}

#[test]
#[cfg(feature = "hot-reload")]
fn test_reload_failure_keeps_old_library() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let bad_path = build_fixture("missing-export-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    unsafe { registry.load(&dylib_path) }.expect("initial load should succeed");
    // SAFETY: The fixture exports `add` as `extern "C" fn(i32, i32) -> i32`, the exact `T`
    // requested. The copied pointer stays valid for the later calls because a rejected `reload`
    // returns its error before replacing the registry entry (the `expect_err` below panics
    // otherwise), so `test_plugin` stays loaded.
    let add_before_rejection = unsafe {
        registry
            .symbol_value::<extern "C" fn(i32, i32) -> i32>("test_plugin", b"add\0")
            .expect("old export lookup should succeed before reload")
            .expect("old add export should exist before reload")
    };
    assert_eq!(
        add_before_rejection(17, 25),
        42,
        "the original export must be callable before candidate validation"
    );

    // SAFETY: `bad_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let err = unsafe { registry.reload("test_plugin", &bad_path) }.expect_err("reload should reject invalid candidate");
    assert!(
        matches!(err, DylibError::SymbolNotFound { .. }),
        "expected SymbolNotFound, got: {:?}",
        err,
    );

    assert!(registry.is_loaded("test_plugin"));
    let meta = registry
        .loaded_libraries()
        .find(|meta| meta.name == "test_plugin")
        .expect("old library should remain loaded");
    assert_eq!(meta.version, "0.1.0");
    assert!(registry.exports("test_plugin").is_ok());
    // SAFETY: `T` again matches the fixture's `add` export exactly, and `registry` still holds the
    // original `test_plugin` image after the rejected reload (asserted just above), so the returned
    // pointer refers to mapped code.
    let add_after_rejection = unsafe {
        registry
            .symbol_value::<extern "C" fn(i32, i32) -> i32>("test_plugin", b"add\0")
            .expect("old export lookup should succeed after failed reload")
            .expect("old add export should remain present after failed reload")
    };
    assert!(
        std::ptr::fn_addr_eq(add_before_rejection, add_after_rejection),
        "failed candidate validation must retain the original export address"
    );
    assert_eq!(
        add_before_rejection(-9, 14),
        5,
        "the pre-reload function pointer must remain callable after rejection"
    );
    assert_eq!(
        add_after_rejection(81, -39),
        42,
        "the registry must still resolve and call the original export"
    );
}

#[test]
#[cfg(feature = "hot-reload")]
fn test_reload_rejects_manifest_name_change() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let other_path = build_fixture("renamed-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    unsafe { registry.load(&dylib_path) }.expect("initial load should succeed");

    // SAFETY: `other_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let err =
        unsafe { registry.reload("test_plugin", &other_path) }.expect_err("reload should reject manifest name changes");

    assert!(
        matches!(
            err,
            DylibError::ReloadNameMismatch {
                ref expected,
                ref got
            } if expected == "test_plugin" && got == "renamed_plugin"
        ),
        "expected ReloadNameMismatch, got: {:?}",
        err,
    );
    assert!(registry.is_loaded("test_plugin"));
    assert!(!registry.is_loaded("renamed_plugin"));
}

#[test]
fn test_unload_not_loaded() {
    let mut registry = FunctionRegistry::new();
    let err = registry
        .unload("nonexistent")
        .expect_err("unload nonexistent should fail");

    assert!(
        matches!(err, DylibError::NotLoaded { .. }),
        "expected NotLoaded, got: {:?}",
        err,
    );
}

#[test]
fn test_plugin_last_error_across_dylib_boundary() {
    use std::ffi::CStr;

    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("error-plugin");

    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let library = unsafe { registry.load(&dylib_path) }.expect("load should succeed");
    let meta = library.metadata();
    assert_eq!(meta.name, "error_plugin");

    // The plugin holds its own copy of acacia-dylib, so its message reaches this
    // copy, where C# reads it, only through the host it got from `load`.
    // SAFETY: the fixture exports `trigger_error` as `extern "C" fn() -> i32`, the
    // type requested, and the registry keeps it mapped. `acacia_plugin_last_error`
    // returns this thread's NUL-terminated message, which nothing on this thread
    // replaces before `CStr::from_ptr` reads it.
    unsafe {
        let trigger = registry
            .symbol_value::<extern "C" fn() -> i32>("error_plugin", b"trigger_error\0")
            .unwrap()
            .expect("trigger_error should exist");

        assert_eq!(trigger(), -1);

        let ptr = acacia_dylib::acacia_plugin_last_error();
        let msg = CStr::from_ptr(ptr as *const std::ffi::c_char);
        assert_eq!(msg.to_str().unwrap(), "error-plugin failure: boom");
    }
}

#[test]
fn test_symbol_value_present_absent_and_unknown() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let library = unsafe { registry.load(&dylib_path) }.expect("load should succeed");
    let meta = library.metadata();
    assert_eq!(meta.name, "test_plugin");

    // A present function symbol resolves to `Some` and is callable through the
    // returned pointer.
    // SAFETY: `add` is exported by the fixture as `extern "C" fn(i32, i32) -> i32`.
    let add = unsafe { registry.symbol_value::<extern "C" fn(i32, i32) -> i32>("test_plugin", b"add\0") }
        .expect("symbol_value must not error for a loaded plugin")
        .expect("`add` should be present");
    assert_eq!(add(2, 3), 5);

    // An unknown plugin name is a hard error (`NotLoaded`).
    // SAFETY: the name lookup fails before any symbol resolution.
    let err = unsafe { registry.symbol_value::<extern "C" fn()>("no_such_plugin", b"add\0") }
        .expect_err("an unknown plugin name must error");
    assert!(matches!(err, DylibError::NotLoaded { .. }), "got: {err:?}");

    // SAFETY: `b"bad\0symbol"` has an interior NUL, so libloading rejects the name while building
    // the C string, before any `dlsym` call; no `extern "C" fn()` value is ever produced, so the
    // type claim is never relied on.
    let err = unsafe { registry.symbol_value::<extern "C" fn()>("test_plugin", b"bad\0symbol") }
        .expect_err("a malformed symbol name must not be reported as absent");
    assert!(matches!(err, DylibError::SymbolLookupFailed { .. }), "got: {err:?}");
}

#[test]
fn test_plugin_info_size_snapshot() {
    insta::assert_json_snapshot!("plugin_info_size", std::mem::size_of::<PluginInfo>());
}

#[test]
fn test_plugin_export_size_snapshot() {
    insta::assert_json_snapshot!("plugin_export_size", std::mem::size_of::<PluginExport>());
}
