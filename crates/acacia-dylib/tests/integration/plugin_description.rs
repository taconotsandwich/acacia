use acacia_dylib::{
    DylibError, FunctionRegistry, PLUGIN_ABI, PluginExport, PluginFault, PluginFunctionError, PluginHost, PluginInfo,
};

use crate::lock_phase_gate;
use crate::support::build_fixture;

#[test]
fn test_abi_mismatch() {
    let _phase_gate_guard = lock_phase_gate();
    const UNSUPPORTED: u32 = PLUGIN_ABI + 1;
    let dylib_path = build_fixture("bad-abi-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let err = unsafe { registry.load(&dylib_path) }.expect_err("should fail with ABI mismatch");

    assert!(
        matches!(
            err,
            DylibError::Plugin(PluginFault::AbiMismatch {
                expected: PLUGIN_ABI,
                got: UNSUPPORTED
            })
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
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let err = unsafe { registry.load(&dylib_path) }.expect_err("should fail with SymbolNotFound");

    assert!(
        matches!(err, DylibError::SymbolNotFound { .. }),
        "expected SymbolNotFound, got: {:?}",
        err,
    );
}

#[test]
fn test_empty_plugin() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("empty-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let err = unsafe { registry.load(&dylib_path) }.expect_err("should fail with EmptyPlugin");

    assert!(
        matches!(err, DylibError::Plugin(PluginFault::EmptyPlugin { .. })),
        "expected EmptyPlugin, got: {:?}",
        err,
    );
}

#[test]
fn test_invalid_plugin_description() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("invalid-info-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let err = unsafe { registry.load(&dylib_path) }.expect_err("should fail with InvalidPlugin");

    assert!(
        matches!(err, DylibError::Plugin(PluginFault::InvalidPlugin { .. })),
        "expected InvalidPlugin, got: {:?}",
        err,
    );
}

/// The project key and the plugin's declared name can both differ from the
/// library's, so the entry symbol follows the file: one renamed on disk reports
/// the symbol it was expected to carry.
#[test]
fn test_entry_symbol_follows_the_library_file_name() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let directory = tempfile::tempdir().expect("create temporary directory");
    let renamed = directory.path().join(acacia_dylib::dylib_filename("other-name"));
    std::fs::copy(&dylib_path, &renamed).expect("copy fixture plugin");

    // SAFETY: `renamed` is a byte copy of a fixture this workspace built from trusted
    // `export_plugin!` code.
    let err = unsafe { FunctionRegistry::new().load(&renamed) }.expect_err("should fail with EntryNotFound");

    assert!(
        matches!(
            &err,
            DylibError::EntryNotFound { symbol, .. } if symbol == "acacia_plugin_entry_other_name"
        ),
        "expected EntryNotFound, got: {:?}",
        err,
    );
}

#[test]
fn test_c_plugin_loads_through_the_public_header() {
    let directory = tempfile::tempdir().expect("create temporary directory");
    let library_path = crate::support::build_c_fixture(directory.path());
    let mut registry = FunctionRegistry::new();
    // SAFETY: `library_path` is the C fixture this test just compiled against `acacia_plugin.h`.
    let library = unsafe { registry.load(&library_path) }.expect("load should succeed");

    assert_eq!(library.metadata().name, "c_plugin");
    assert_eq!(library.metadata().version, "1.2.3");
    assert_eq!(registry.exports("c_plugin").unwrap(), ["c_add"]);

    // The header generated from the API file signs each export, so bindings from
    // the same file find it and bindings from another don't.
    assert!(acacia_dylib::plugin_function("c_plugin", "c_add", "i32(i32,i32)").is_ok());
    assert_eq!(
        acacia_dylib::plugin_function("c_plugin", "c_add", "i64(i32,i32)"),
        Err(PluginFunctionError::Mismatch {
            plugin: "c_plugin".into(),
            function: "c_add".into(),
            expected: "i64(i32,i32)".into(),
            found: "i32(i32,i32)".into(),
        })
    );

    // SAFETY: the fixture exports these with exactly these signatures.
    unsafe {
        let add = registry
            .symbol_value::<extern "C" fn(i32, i32) -> i32>("c_plugin", b"c_add\0")
            .unwrap()
            .expect("c_add should be public");
        assert_eq!(add(2, 3), 5);

        let load_calls = registry
            .symbol_value::<extern "C" fn() -> i32>("c_plugin", b"c_plugin_load_calls\0")
            .unwrap()
            .expect("c_plugin_load_calls should be public");
        assert_eq!(load_calls(), 1, "the engine should have called load once");

        for (symbol, size) in [
            (&b"c_plugin_info_size\0"[..], size_of::<PluginInfo>()),
            (&b"c_plugin_export_size\0"[..], size_of::<PluginExport>()),
            (&b"c_plugin_host_size\0"[..], size_of::<PluginHost>()),
        ] {
            let declared = registry
                .symbol_value::<extern "C" fn() -> usize>("c_plugin", symbol)
                .unwrap()
                .expect("the size getter should be public");
            assert_eq!(declared(), size, "{}", String::from_utf8_lossy(symbol));
        }
    }
}
