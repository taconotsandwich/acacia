use acacia_asset::{hash_bytes, hash_file};
use acacia_dylib::{DylibError, FunctionRegistry};

use super::{build_fixture, lock_phase_gate};

#[test]
fn verified_load_rejects_a_library_digest_mismatch() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let wrong_digest = hash_bytes(b"not the fixture library");
    let mut registry = FunctionRegistry::new();

    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let error = unsafe { registry.load_verified(&dylib_path, &wrong_digest) }
        .expect_err("mismatched library digest must fail before registration");

    assert!(matches!(
        error,
        DylibError::LibraryDigestMismatch {
            ref path,
            ref expected,
            ..
        } if path == &dylib_path && expected == &wrong_digest
    ));
    assert_eq!(registry.loaded_libraries().count(), 0);
}

#[test]
fn native_importer_capability_requires_a_verified_library() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let library = unsafe { registry.load(&dylib_path) }.expect("load fixture plugin");

    let error = library
        .native_importers("engine-2026.07", "fixture-package")
        .expect_err("unverified libraries cannot declare importer provenance");

    assert!(matches!(
        error,
        DylibError::UnverifiedNativeImporterLibrary {
            ref library,
            ..
        } if library == "test_plugin"
    ));
}

#[test]
fn native_importer_capability_rejects_a_package_mismatch() {
    let _phase_gate_guard = lock_phase_gate();
    let dylib_path = build_fixture("test-plugin");
    let library_sha256 = hash_file(&dylib_path).expect("hash fixture plugin");
    let mut registry = FunctionRegistry::new();
    // SAFETY: `dylib_path` is a fixture this workspace built from trusted `export_plugin!` code.
    let library = unsafe { registry.load_verified(&dylib_path, &library_sha256) }
        .expect("load verified fixture plugin");

    let error = library
        .native_importers("engine-2026.07", "other-package")
        .expect_err("plugin declaration cannot override host package identity");

    assert!(
        matches!(
            error,
            DylibError::InvalidNativeImporterCapability {
                ref reason,
                ..
            } if reason.contains("expected host package 'other-package'")
        ),
        "expected host package mismatch, got {error:?}"
    );
}
