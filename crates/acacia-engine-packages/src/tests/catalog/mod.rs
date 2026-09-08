use super::*;

#[test]
fn catalog_hash_includes_server_runtime_features() {
    let original = *package_spec("acacia-core").unwrap();
    let mut changed = original;
    changed.server_runtime_features = &["different-server-feature"];

    assert_ne!(
        catalog_hash_for(&[original], ""),
        catalog_hash_for(&[changed], "")
    );

    let original = *package_spec("acacia-tilemap").unwrap();
    let mut changed = original;
    changed.managed_feature_inherits_requires = !original.managed_feature_inherits_requires;

    assert_ne!(
        catalog_hash_for(&[original], ""),
        catalog_hash_for(&[changed], "")
    );
}

/// A catalog-independent spec: the facade hash contracts below prove the
/// hash function covers their field for any spec, without inspecting the
/// authored catalog source.
fn facade_probe_spec() -> EnginePackageSpec {
    EnginePackageSpec {
        id: "acacia-probe",
        display_name: "Probe",
        description: "facade hash probe",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[],
        managed_feature_inherits_requires: true,
        crates: &[],
        bundle_artifacts: &[],
        runtime_features: &[],
        server_runtime_features: &[],
        import_features: &[],
        scripting_features: &[],
        scripting_ffi_features: &[],
        editor_features: &[],
        editor_manifest_features: &[],
        editor_runtime_features: &[],
        editor_shell_features: &[],
        facade_features: &[],
        runtime_feature_entries: &[],
        import_feature_entries: &[],
        scripting_feature_entries: &[],
        scripting_ffi_feature_entries: &[],
        editor_feature_entries: &[],
        editor_manifest_feature_entries: &[],
        editor_runtime_feature_entries: &[],
        editor_shell_feature_entries: &[],
        facade_feature_entries: &[],
    }
}

#[test]
fn catalog_hash_includes_facade_features() {
    let original = facade_probe_spec();
    let mut changed = original;
    changed.facade_features = &["different-facade-feature"];

    assert_ne!(
        catalog_hash_for(&[original], ""),
        catalog_hash_for(&[changed], "")
    );
}

#[test]
fn catalog_hash_includes_facade_feature_entries() {
    let original = facade_probe_spec();
    let mut changed = original;
    changed.facade_feature_entries = &["different-facade-entry"];

    assert_ne!(
        catalog_hash_for(&[original], ""),
        catalog_hash_for(&[changed], "")
    );
}

#[test]
fn catalog_hash_includes_managed_source_rules() {
    assert_ne!(
        catalog_hash_for(&[], "first rules"),
        catalog_hash_for(&[], "changed rules")
    );
}
