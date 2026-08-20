use super::*;

#[test]
fn cargo_feature_env_var_matches_the_name_cargo_exports() {
    assert_eq!(
        cargo_feature_env_var("editor-package-acacia-post"),
        "CARGO_FEATURE_EDITOR_PACKAGE_ACACIA_POST"
    );
}

#[test]
fn package_selection_follows_the_activated_cargo_features() {
    assert_eq!(
        packages_enabled_by_cargo_features_with(CargoFeatureContext::EditorShell, |feature| {
            matches!(
                feature,
                "editor-package-acacia-rendering" | "editor-package-acacia-post"
            )
        }),
        vec!["acacia-rendering", "acacia-post"]
    );
    assert!(
        packages_enabled_by_cargo_features_with(CargoFeatureContext::EditorShell, |_| false)
            .is_empty()
    );
}
