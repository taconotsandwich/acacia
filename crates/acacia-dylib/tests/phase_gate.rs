#[cfg(feature = "native-importer")]
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

#[cfg(feature = "native-importer")]
use acacia_asset::ImporterSettings;
#[cfg(feature = "native-importer")]
use acacia_dylib::{
    decode_native_importer_message, encode_native_importer_message, NativeAnalyzeRequest,
    NativeAnalyzeResult, NativeFingerprintRequest, NativeFingerprintResult, NativeImportProfile,
    NativeImportRequest, NativeImportResult, NativeImporterStage, NativeTextureFormat,
};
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
    let library = registry.load(&dylib_path).expect("load should succeed");
    let meta = library.metadata();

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
#[cfg(feature = "native-importer")]
fn test_native_importer_capability_invokes_complete_contract() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let temp = tempfile::tempdir().expect("create temporary directory");
    let source_path = temp.path().join("source.fixture");
    std::fs::write(&source_path, b"fixture source").expect("write fixture source");
    let cache_dir = temp.path().join("cache");

    let mut registry = FunctionRegistry::new();
    let library = registry.load(&dylib_path).expect("load fixture plugin");
    let importers = library
        .native_importers()
        .expect("validate importer capability")
        .expect("fixture declares importer capability");
    assert_eq!(importers.len(), 1);
    let importer = importers.into_iter().next().expect("one importer");
    assert_eq!(importer.library_name(), "test_plugin");
    assert_eq!(importer.id(), "fixture-native");
    assert_eq!(importer.algorithm_version(), "1");
    assert_eq!(importer.package(), "fixture-package");
    assert_eq!(importer.extensions(), &["fixture"]);
    assert_eq!(importer.stage(), NativeImporterStage::Source);

    let source = source_path.to_string_lossy().into_owned();
    let analyze_request = encode_native_importer_message(&NativeAnalyzeRequest {
        source: source.clone(),
        asset_dir: temp.path().to_string_lossy().into_owned(),
        settings: ImporterSettings::empty(),
    })
    .expect("encode analyze request");
    let analyze_response = importer
        .invoke_analyze(&analyze_request)
        .expect("invoke analyze");
    let analysis: NativeAnalyzeResult =
        decode_native_importer_message(&analyze_response).expect("decode analyze result");
    assert_eq!(
        analysis.fingerprint_inputs,
        vec![format!("{source}.dependency")]
    );

    registry
        .unload("test_plugin")
        .expect("detach plugin from registry");
    drop(library);
    assert!(!registry.is_loaded("test_plugin"));

    let fingerprint_request = encode_native_importer_message(&NativeFingerprintRequest {
        source: source.clone(),
    })
    .expect("encode fingerprint request");
    let fingerprint_response = importer
        .invoke_fingerprint_salt(&fingerprint_request)
        .expect("invoke fingerprint after registry unload");
    let fingerprint: NativeFingerprintResult =
        decode_native_importer_message(&fingerprint_response).expect("decode fingerprint result");
    assert_eq!(fingerprint.salt, format!("fixture:{source}"));

    let import_request = encode_native_importer_message(&NativeImportRequest {
        asset_id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_owned(),
        source_path: source.clone(),
        cache_dir: cache_dir.to_string_lossy().into_owned(),
        dependencies: vec!["11111111-2222-3333-4444-555555555555".to_owned()],
        asset_dir: Some(temp.path().to_string_lossy().into_owned()),
        source_relative_path: Some("source.fixture".to_owned()),
        asset_ids_by_path: BTreeMap::new(),
        fingerprint_inputs: vec!["existing.input".to_owned()],
        settings: ImporterSettings::empty(),
        active_profile: NativeImportProfile {
            name: "desktop".to_owned(),
            texture_format: NativeTextureFormat::Original,
            max_texture_size: 4_096,
        },
    })
    .expect("encode import request");
    let import_response = importer
        .invoke_import(&import_request)
        .expect("invoke import");
    let result: NativeImportResult =
        decode_native_importer_message(&import_response).expect("decode import result");
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "FixtureNativeAsset");
    assert_eq!(
        std::fs::read(&result.outputs[0].output_path).expect("read imported output"),
        b"fixture source"
    );
    assert_eq!(
        result.fingerprint_inputs,
        vec![
            "existing.input".to_owned(),
            format!("{source}.import-dependency")
        ]
    );
}

#[test]
#[cfg(feature = "native-importer")]
fn test_native_importer_capability_rejects_abi_mismatch() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("renamed-plugin");
    let mut registry = FunctionRegistry::new();
    let library = registry
        .load(&dylib_path)
        .expect("base plugin manifest is valid");

    let error = library
        .native_importers()
        .expect_err("mismatched importer ABI must fail");
    assert!(
        matches!(
            error,
            DylibError::NativeImporterAbiMismatch {
                ref library,
                expected: ABI_V1,
                got: 999,
            } if library == "renamed_plugin"
        ),
        "expected native importer ABI mismatch, got {error:?}"
    );
}

#[test]
fn test_abi_mismatch() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("bad-abi-plugin");
    let mut registry = FunctionRegistry::new();
    let err = registry
        .load(&dylib_path)
        .err()
        .expect("should fail with ABI mismatch");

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
        .err()
        .expect("should fail with SymbolNotFound");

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
        .err()
        .expect("should fail with EmptyManifest");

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
        .err()
        .expect("should fail with ManifestPanic");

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
        .err()
        .expect("second load should fail with DuplicateName");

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
#[cfg(feature = "hot-reload")]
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
#[cfg(feature = "hot-reload")]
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
#[cfg(feature = "hot-reload")]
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
    let library = registry.load(&dylib_path).expect("load should succeed");
    let meta = library.metadata();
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
    let library = registry.load(&dylib_path).expect("load should succeed");
    let meta = library.metadata();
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
        unsafe { registry.symbol_value::<extern "C" fn()>("test_plugin", b"_acacia_scripts\0") }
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

    let err = unsafe {
        registry.symbol_value::<extern "C" fn()>("test_plugin", b"bad\0symbol")
    }
    .expect_err("a malformed symbol name must not be reported as absent");
    assert!(
        matches!(err, DylibError::SymbolLookupFailed { .. }),
        "got: {err:?}"
    );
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
