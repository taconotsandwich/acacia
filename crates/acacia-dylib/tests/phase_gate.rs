use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use acacia_dylib::{DylibError, ExportEntry, FunctionRegistry, LibManifest, ABI_V1};

static PHASE_GATE: Mutex<()> = Mutex::new(());

fn lock_phase_gate() -> MutexGuard<'static, ()> {
    PHASE_GATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn build_fixture(name: &str) -> PathBuf {
    let fixture_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name);

    let cargo = env!("CARGO");
    let output = std::process::Command::new(cargo)
        .arg("build")
        .current_dir(&fixture_dir)
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .expect("failed to run cargo build");

    assert!(
        output.status.success(),
        "cargo build failed for fixture `{}`:\nstdout: {}\nstderr: {}",
        name,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    acacia_dylib::dylib_output_path(&fixture_dir, name, "debug")
}

#[test]
fn test_load_and_validate() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    let meta = registry.load(&dylib_path).expect("load should succeed");

    assert_eq!(meta.name, "test_plugin");
    assert_eq!(meta.version, "0.1.0");

    let exports = registry
        .exports("test_plugin")
        .expect("exports lookup should succeed");
    assert!(exports.contains(&"add".to_string()));
    assert!(exports.contains(&"get_value".to_string()));
    assert_eq!(exports.len(), 2);
}

#[test]
fn test_call_export() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");

    unsafe {
        let lib = libloading::Library::new(&dylib_path).expect("library should load");
        let add: libloading::Symbol<unsafe extern "C" fn(i32, i32) -> i32> =
            lib.get(b"add\0").expect("add symbol should exist");
        assert_eq!(add(2, 3), 5);
    }
}

#[test]
fn test_abi_mismatch() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("bad-abi-plugin");
    let mut registry = FunctionRegistry::new();
    let err = registry
        .load(&dylib_path)
        .expect_err("should fail with ABI mismatch");

    assert!(
        matches!(
            err,
            DylibError::AbiMismatch {
                expected: acacia_dylib::ABI_V1,
                got: 999
            }
        ),
        "expected AbiMismatch, got: {:?}",
        err,
    );
}

#[test]
fn test_missing_export() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("missing-export-plugin");
    let mut registry = FunctionRegistry::new();
    let err = registry
        .load(&dylib_path)
        .expect_err("should fail with SymbolNotFound");

    assert!(
        matches!(err, DylibError::SymbolNotFound { .. }),
        "expected SymbolNotFound, got: {:?}",
        err,
    );
}

#[test]
fn test_empty_manifest() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("empty-manifest-plugin");
    let mut registry = FunctionRegistry::new();
    let err = registry
        .load(&dylib_path)
        .expect_err("should fail with EmptyManifest");

    assert!(
        matches!(err, DylibError::EmptyManifest { .. }),
        "expected EmptyManifest, got: {:?}",
        err,
    );
}

#[test]
fn test_panicking_manifest() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("panicking-manifest-plugin");
    let mut registry = FunctionRegistry::new();
    let err = registry
        .load(&dylib_path)
        .expect_err("should fail with ManifestPanic");

    assert!(
        matches!(err, DylibError::ManifestPanic { .. }),
        "expected ManifestPanic, got: {:?}",
        err,
    );
}

#[test]
fn test_duplicate_name() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    registry
        .load(&dylib_path)
        .expect("first load should succeed");

    let err = registry
        .load(&dylib_path)
        .expect_err("second load should fail with DuplicateName");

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
    registry.load(&dylib_path).expect("load should succeed");

    registry
        .unload("test_plugin")
        .expect("unload should succeed");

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
    registry.load(&dylib_path).expect("load should succeed");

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
fn test_reload() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    registry
        .load(&dylib_path)
        .expect("initial load should succeed");

    let meta = registry
        .reload("test_plugin", &dylib_path)
        .expect("reload should succeed");

    assert_eq!(meta.name, "test_plugin");
    assert_eq!(meta.version, "0.1.0");
    assert_eq!(registry.loaded_libraries().count(), 1);
}

#[test]
fn test_reload_failure_keeps_old_library() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let bad_path = build_fixture("missing-export-plugin");
    let mut registry = FunctionRegistry::new();
    registry
        .load(&dylib_path)
        .expect("initial load should succeed");

    let err = registry
        .reload("test_plugin", &bad_path)
        .expect_err("reload should reject invalid candidate");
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
}

#[test]
fn test_reload_rejects_manifest_name_change() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let other_path = build_fixture("renamed-plugin");
    let mut registry = FunctionRegistry::new();
    registry
        .load(&dylib_path)
        .expect("initial load should succeed");

    let err = registry
        .reload("test_plugin", &other_path)
        .expect_err("reload should reject manifest name changes");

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

    // The macro-emitted getter is not a declared export, so loading still
    // validates cleanly against the manifest's `exports` list.
    let mut registry = FunctionRegistry::new();
    let meta = registry.load(&dylib_path).expect("load should succeed");
    assert_eq!(meta.name, "error_plugin");

    unsafe {
        let lib = libloading::Library::new(&dylib_path).expect("library should load");

        let trigger: libloading::Symbol<unsafe extern "C" fn() -> i32> = lib
            .get(b"trigger_error\0")
            .expect("trigger_error should exist");
        let get_last_error: libloading::Symbol<unsafe extern "C" fn() -> *const u8> = lib
            .get(b"acacia_plugin_get_last_error\0")
            .expect("acacia_plugin_get_last_error should exist");

        assert_eq!(trigger(), -1);

        let ptr = get_last_error();
        let msg = CStr::from_ptr(ptr as *const std::ffi::c_char);
        assert_eq!(msg.to_str().unwrap(), "error-plugin failure: boom");
    }
}

#[test]
fn test_symbol_value_present_absent_and_unknown() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    let meta = registry.load(&dylib_path).expect("load should succeed");
    assert_eq!(meta.name, "test_plugin");

    // A present function symbol resolves to `Some` and is callable through the
    // returned pointer.
    // SAFETY: `add` is exported by the fixture as `extern "C" fn(i32, i32) -> i32`.
    let add =
        unsafe { registry.symbol_value::<extern "C" fn(i32, i32) -> i32>("test_plugin", b"add\0") }
            .expect("symbol_value must not error for a loaded plugin")
            .expect("`add` should be present");
    assert_eq!(add(2, 3), 5);

    // A symbol the plugin does not export is `Ok(None)`, never an error: this is
    // the exact "plain plugin, not a script plugin" signal the runtime's
    // `plugin_bears_scripts` probe relies on.
    // SAFETY: reading a fn-pointer value; a missing symbol short-circuits to None
    // before any dereference.
    let missing =
        unsafe { registry.symbol_value::<extern "C" fn()>("test_plugin", b"_acacia_scripts_v1\0") }
            .expect("a missing symbol must be Ok(None), never an error");
    assert!(
        missing.is_none(),
        "an unexported symbol must resolve to None"
    );

    // An unknown plugin name is a hard error (`NotLoaded`).
    // SAFETY: the name lookup fails before any symbol resolution.
    let err = unsafe { registry.symbol_value::<extern "C" fn()>("no_such_plugin", b"add\0") }
        .expect_err("an unknown plugin name must error");
    assert!(matches!(err, DylibError::NotLoaded { .. }), "got: {err:?}");
}

#[test]
fn test_manifest_size_snapshot() {
    insta::assert_json_snapshot!("lib_manifest_size", std::mem::size_of::<LibManifest>());
}

#[test]
fn test_export_entry_size_snapshot() {
    insta::assert_json_snapshot!("export_entry_size", std::mem::size_of::<ExportEntry>());
}

#[test]
fn test_abi_version_snapshot() {
    insta::assert_json_snapshot!("abi_version", ABI_V1);
}
