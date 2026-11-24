use std::collections::BTreeSet;

fn manifest() -> toml::Table {
    toml::from_str(include_str!("../../../Cargo.toml")).expect("CLI manifest should parse")
}

fn feature_members(manifest: &toml::Table, feature: &str) -> BTreeSet<String> {
    manifest["features"][feature]
        .as_array()
        .unwrap_or_else(|| panic!("feature '{feature}' should be an array"))
        .iter()
        .map(|member| {
            member
                .as_str()
                .unwrap_or_else(|| panic!("feature '{feature}' members should be strings"))
                .to_string()
        })
        .collect()
}

/// A feature's command families: its members other than the engine package
/// features `just packages sync` generates, which each forward the package to
/// the build tool's feature of the same name.
fn command_families(manifest: &toml::Table, feature: &str) -> BTreeSet<String> {
    feature_members(manifest, feature)
        .into_iter()
        .filter(|member| {
            !feature_members(manifest, member).contains(&format!("acacia-build?/{member}"))
        })
        .collect()
}

#[test]
fn build_validation_is_owned_by_build_crate() {
    let manifest = manifest();

    assert_eq!(
        feature_members(&manifest, "build"),
        BTreeSet::from(["dep:acacia-build".to_string()]),
        "CLI build feature should depend on the build crate only",
    );
    let dependencies = manifest["dependencies"]
        .as_table()
        .expect("CLI dependencies should be a table");
    assert!(
        !dependencies.contains_key("acacia-core") && !dependencies.contains_key("acacia-loader"),
        "CLI must not own build validation dependencies directly"
    );
}

#[test]
fn default_features_expose_project_commands() {
    let manifest = manifest();

    assert_eq!(
        command_families(&manifest, "default"),
        BTreeSet::from([
            "build".to_string(),
            "lighting".to_string(),
            "run".to_string(),
            "test".to_string(),
        ]),
    );
    assert_eq!(
        feature_members(&manifest, "run"),
        BTreeSet::from(["build".to_string(), "dep:acacia-run".to_string()]),
        "run must retain its build dependency",
    );
}

#[test]
fn full_feature_exposes_every_optional_command_family() {
    let manifest = manifest();

    assert_eq!(
        feature_members(&manifest, "full"),
        BTreeSet::from([
            "default".to_string(),
            "editor".to_string(),
            "import".to_string(),
        ]),
    );
    let mut families = command_families(&manifest, "default");
    families.extend(command_families(&manifest, "full"));
    families.remove("default");
    assert_eq!(
        families,
        BTreeSet::from([
            "build".to_string(),
            "editor".to_string(),
            "import".to_string(),
            "lighting".to_string(),
            "run".to_string(),
            "test".to_string(),
        ]),
    );
}
