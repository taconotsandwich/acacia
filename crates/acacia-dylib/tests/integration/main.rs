#[cfg(feature = "native-importer")]
use std::collections::BTreeMap;
#[cfg(feature = "native-importer")]
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

#[cfg(feature = "native-importer")]
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAnalyzeRequest, ImportAssetDependency,
    ImportExecuteRequest, ImportPrimaryInput, ImportSourceInput, ImportTarget,
    ImportValidateSettingsRequest, ImporterActionIdentity, ImporterImplementation, ImporterRequest,
    ImporterResponse, ImporterSettings, hash_file,
};
use acacia_dylib::{ABI_V1, DylibError, ExportEntry, FunctionRegistry, LibManifest};

#[cfg(feature = "native-importer")]
mod native_importer_provenance;
mod support;

use support::build_fixture;

static PHASE_GATE: Mutex<()> = Mutex::new(());

fn lock_phase_gate() -> MutexGuard<'static, ()> {
    PHASE_GATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn test_load_and_validate() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let library = unsafe { registry.load(&dylib_path) }.expect("load should succeed");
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
#[cfg(feature = "native-importer")]
fn test_native_importer_capability_invokes_strict_action_contract() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let temp = tempfile::tempdir().expect("create temporary directory");
    let source_path = temp.path().join("source.fixture");
    std::fs::write(&source_path, b"fixture source").expect("write fixture source");
    let cache_dir = temp.path().join("cache");
    let library_sha256 = hash_file(&dylib_path).expect("hash fixture plugin");

    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let library = unsafe { registry.load_verified(&dylib_path, &library_sha256) }
        .expect("load verified fixture plugin");
    let importers = library
        .native_importers("engine-2026.07", "fixture-package")
        .expect("validate importer capability")
        .expect("fixture declares importer capability");
    assert_eq!(importers.len(), 1);
    let importer = importers.into_iter().next().expect("one importer");
    assert_eq!(importer.library_name(), "test_plugin");
    assert_eq!(importer.library_sha256(), &library_sha256);
    assert_eq!(
        importer.implementation(),
        &ImporterImplementation::Native {
            library_sha256: library_sha256.clone()
        }
    );
    let catalog_entry = importer.catalog_entry();
    assert_eq!(catalog_entry.engine_identity(), "engine-2026.07");
    assert_eq!(catalog_entry.metadata().id, "fixture-native");
    assert_eq!(catalog_entry.metadata().algorithm_version, "1");
    assert_eq!(catalog_entry.metadata().package, "fixture-package");
    assert_eq!(catalog_entry.metadata().extensions, ["fixture"]);
    assert!(catalog_entry.settings_schema().fields().is_empty());

    let source = source_path.to_string_lossy().into_owned();
    let asset_id = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"
        .parse()
        .expect("asset id");
    let dependency_id = "11111111-2222-3333-4444-555555555555"
        .parse()
        .expect("dependency id");
    let source_key = AssetKey::project("assets/source.fixture").expect("canonical source key");
    let dependency_key =
        AssetKey::project("assets/dependency.fixture").expect("canonical dependency key");
    let target = ImportTarget::default();
    let analyze_request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.clone(),
        temp.path().to_string_lossy(),
        ImporterSettings::empty(),
        target.clone(),
        BTreeMap::from([(source_key, asset_id), (dependency_key, dependency_id)]),
    )
    .expect("strict analyze request");
    assert_eq!(
        importer
            .invoke(&ImporterRequest::ValidateSettings(
                ImportValidateSettingsRequest {
                    settings: ImporterSettings::empty(),
                },
            ))
            .expect("validate settings"),
        ImporterResponse::SettingsValidated
    );
    let analyze_response = importer
        .invoke(&ImporterRequest::Analyze(analyze_request.clone()))
        .expect("invoke analyze");
    let ImporterResponse::Analyzed(analysis) = analyze_response else {
        panic!("analyze action returned the wrong response");
    };
    assert_eq!(
        analysis.source_inputs(),
        &[PathBuf::from(format!("{source}.dependency"))]
    );
    assert_eq!(analysis.action_variant(), format!("fixture:{source}"));

    registry
        .unload("test_plugin")
        .expect("detach plugin from registry");
    drop(library);
    assert!(!registry.is_loaded("test_plugin"));

    let output_dir = cache_dir.join(target.cache_key());
    std::fs::create_dir_all(&output_dir).expect("create target output directory");
    let importer_identity = ImporterActionIdentity::new(
        catalog_entry.metadata().id.clone(),
        catalog_entry.metadata().algorithm_version.clone(),
        analysis.action_variant(),
        catalog_entry.metadata().package.clone(),
        catalog_entry.engine_identity(),
        catalog_entry.implementation().clone(),
    )
    .expect("native importer action identity");
    let identity = ImportActionIdentity::new(
        ImportPrimaryInput::new(
            asset_id,
            analyze_request.source_key().clone(),
            hash_file(&source_path).expect("hash primary source"),
        )
        .expect("primary source identity"),
        vec![
            ImportSourceInput::new(
                AssetKey::project("source.fixture.dependency").expect("dependency source key"),
                None,
                false,
            )
            .expect("dependency source identity"),
        ],
        vec![
            ImportAssetDependency::new(
                dependency_id,
                None,
                vec!["project://assets/dependency.fixture".to_string()],
            )
            .expect("asset dependency identity"),
        ],
        analyze_request.settings().clone(),
        target,
        importer_identity,
    )
    .expect("complete action identity");
    let execute_request = ImportExecuteRequest::new(
        identity,
        source,
        output_dir.to_string_lossy(),
        temp.path().to_string_lossy(),
    )
    .expect("strict execute request");
    let execute_response = importer
        .invoke(&ImporterRequest::Execute(execute_request))
        .expect("invoke execute after registry unload");
    let ImporterResponse::Executed(result) = execute_response else {
        panic!("execute action returned the wrong response");
    };
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "FixtureNativeAsset");
    assert_eq!(
        std::fs::read(&result.outputs[0].output_path).expect("read imported output"),
        b"fixture source"
    );
    assert_eq!(result.outputs[0].dependencies, [dependency_id]);
}

#[test]
#[cfg(feature = "native-importer")]
fn test_native_importer_capability_rejects_abi_mismatch() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("renamed-plugin");
    let library_sha256 = hash_file(&dylib_path).expect("hash fixture plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let library = unsafe { registry.load_verified(&dylib_path, &library_sha256) }
        .expect("base plugin manifest is valid");

    let error = library
        .native_importers("engine-2026.07", "renamed-plugin")
        .expect_err("mismatched importer ABI must fail");
    assert!(
        matches!(
            error,
            DylibError::NativeImporterAbiMismatch {
                ref library,
                expected: ABI_V1,
                got: u64::MAX,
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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let err = unsafe { registry.load(&dylib_path) }.expect_err("should fail with ABI mismatch");

    assert!(
        matches!(
            err,
            DylibError::AbiMismatch {
                expected: acacia_dylib::ABI_V1,
                got: u64::MAX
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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let err = unsafe { registry.load(&dylib_path) }.expect_err("should fail with SymbolNotFound");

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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let err = unsafe { registry.load(&dylib_path) }.expect_err("should fail with EmptyManifest");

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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let err = unsafe { registry.load(&dylib_path) }.expect_err("should fail with ManifestPanic");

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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    unsafe { registry.load(&dylib_path) }.expect("first load should succeed");

    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let err = unsafe { registry.load(&dylib_path) }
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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    unsafe { registry.load(&dylib_path) }.expect("load should succeed");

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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    unsafe { registry.load(&dylib_path) }.expect("initial load should succeed");

    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let meta =
        unsafe { registry.reload("test_plugin", &dylib_path) }.expect("reload should succeed");

    assert_eq!(meta.metadata().name, "test_plugin");
    assert_eq!(meta.metadata().version, "0.1.0");
    assert_eq!(registry.loaded_libraries().count(), 1);
}

#[test]
#[cfg(feature = "hot-reload")]
fn test_reload_failure_keeps_old_library() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let bad_path = build_fixture("missing-export-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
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

    // SAFETY: `bad_path` is a fixture this workspace built from trusted `export_lib!` code.
    let err = unsafe { registry.reload("test_plugin", &bad_path) }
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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    unsafe { registry.load(&dylib_path) }.expect("initial load should succeed");

    // SAFETY: `other_path` is a fixture this workspace built from trusted `export_lib!` code.
    let err = unsafe { registry.reload("test_plugin", &other_path) }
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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let library = unsafe { registry.load(&dylib_path) }.expect("load should succeed");
    let meta = library.metadata();
    assert_eq!(meta.name, "error_plugin");

    // SAFETY: The registry already mapped `dylib_path`, so this `Library::new` reopens the same
    // image without rerunning initializers and holds its own reference for the block.
    // `trigger_error` and the `export_lib!` getter are exported as `extern "C" fn() -> i32` and
    // `extern "C" fn() -> *const u8`, the exact types requested. The getter returns the NUL-
    // terminated thread-local message `trigger()` just stored, and nothing on this thread replaces
    // it before `CStr::from_ptr` reads it.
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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_lib!` code.
    let library = unsafe { registry.load(&dylib_path) }.expect("load should succeed");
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
