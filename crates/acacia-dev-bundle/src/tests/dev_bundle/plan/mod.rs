use super::*;

fn workspace_profile_root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    editor_build_profile_root(&root)
}

#[test]
fn exact_profile_wins_before_canonical_package_lookup() {
    let selection = resolve_bundle_selector(&workspace_profile_root(), "core").unwrap();
    let plan = selection.plan;

    assert_eq!(selection.source, BuildSelectorSource::Profile);
    assert_eq!(selection.canonical_selector, "core");
    assert_eq!(plan.source, "profile");
    assert_eq!(plan.mode, "core");
    assert_eq!(plan.profile_name.as_deref(), Some("Core"));
}

#[test]
fn canonical_package_selector_uses_minimal_transitive_closure() {
    let selection = resolve_bundle_selector(&workspace_profile_root(), "acacia-ui").unwrap();
    let plan = selection.plan;

    assert_eq!(selection.source, BuildSelectorSource::Package);
    assert_eq!(selection.canonical_selector, "acacia-ui");
    assert_eq!(plan.source, "package");
    assert_eq!(plan.mode, "custom");
    assert_eq!(plan.packages.requested(), &["acacia-ui".to_string()]);
    assert_eq!(
        plan.packages.enabled(),
        &[
            "acacia-core".to_string(),
            "acacia-input".to_string(),
            "acacia-rendering".to_string(),
            "acacia-ui".to_string(),
            "acacia-window".to_string(),
        ]
    );
    assert!(!plan.packages.contains("acacia-editor"));
}

#[test]
fn short_package_selector_is_rejected() {
    let error = resolve_bundle_selector(&workspace_profile_root(), "ui").unwrap_err();

    assert!(error.contains("unknown build selector 'ui'"));
    assert!(error.contains("acacia-ui"));
    assert!(resolve_bundle_selector(&workspace_profile_root(), " acacia-ui").is_err());
}

#[test]
fn required_package_is_a_valid_fallback_without_a_matching_profile() {
    let temp = tempfile::tempdir().unwrap();

    let selection = resolve_bundle_selector(temp.path(), "acacia-core").unwrap();
    let plan = selection.plan;

    assert_eq!(selection.source, BuildSelectorSource::Package);
    assert_eq!(selection.canonical_selector, "acacia-core");
    assert_eq!(plan.source, "package");
    assert_eq!(plan.packages.enabled(), &["acacia-core".to_string()]);
}

#[test]
fn unknown_selector_lists_profiles_and_packages() {
    let err = resolve_bundle_selector(&workspace_profile_root(), "not-real").unwrap_err();

    assert!(err.contains("unknown build selector 'not-real'"));
    assert!(err.contains("profiles:"));
    assert!(err.contains("full"));
    assert!(err.contains("packages:"));
    assert!(err.contains("ui"));
}

#[test]
fn custom_profile_file_and_package_list_use_the_same_resolved_build_plan() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("custom.toml");
    std::fs::write(
        &path,
        "schema = 1\nid = \"custom\"\nname = \"Custom\"\npackages = [\"acacia-rendering2d\", \"acacia-input\"]\n",
    )
    .unwrap();
    let from_file = resolve_bundle_selector(temp.path(), path.to_str().unwrap()).unwrap();
    let from_list = resolve_bundle_selector(temp.path(), "acacia-rendering2d,acacia-input").unwrap();
    assert_eq!(from_file.source, BuildSelectorSource::Profile);
    assert_eq!(from_list.source, BuildSelectorSource::Custom);
    assert_eq!(from_file.plan.packages, from_list.plan.packages);
    assert!(!from_file.plan.packages.contains("acacia-navigation2d"));
    assert!(!from_file.plan.packages.contains("acacia-navigation3d"));
}
