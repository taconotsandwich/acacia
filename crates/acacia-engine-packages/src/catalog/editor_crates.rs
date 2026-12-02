use super::RawEnginePackageSpec;

/// An editor crate belongs to its package, and its runtime half is one of
/// those editor crates. The package's features determine which images link it.
pub(super) fn validate_editor_crates(package: &RawEnginePackageSpec) {
    for runtime_crate in &package.editor_runtime_crates {
        assert!(
            package.editor_crates.contains(runtime_crate),
            "engine package {} lists editor runtime crate {} that is not among its editor crates",
            package.id,
            runtime_crate
        );
    }
    for editor_crate in &package.editor_crates {
        assert!(
            package.crates.contains(editor_crate),
            "engine package {} lists editor crate {} that is not among its crates",
            package.id,
            editor_crate
        );
    }
    if package.kind == "required" {
        assert!(
            package.editor_features.is_empty() && package.editor_app_features.is_empty(),
            "required engine package {} must not declare editor features",
            package.id
        );
    } else {
        assert!(
            package.editor_crates.is_empty()
                || !(package.editor_features.is_empty() && package.editor_app_features.is_empty()),
            "engine package {} has editor crates but no editor feature to link them with",
            package.id
        );
    }
}
