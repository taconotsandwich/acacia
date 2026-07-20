pub mod error;
pub mod manifest;
pub mod merge_tool;
pub mod new_project;
pub mod pkg;

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    fn manifest() -> toml::Table {
        toml::from_str(include_str!("../Cargo.toml")).expect("CLI manifest should parse")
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
            !dependencies.contains_key("acacia-core")
                && !dependencies.contains_key("acacia-loader"),
            "CLI must not own build validation dependencies directly"
        );
    }

    #[test]
    fn default_features_expose_build_and_run_commands() {
        let manifest = manifest();

        assert_eq!(
            feature_members(&manifest, "default"),
            BTreeSet::from(["build".to_string(), "run".to_string()]),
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
                "build".to_string(),
                "editor".to_string(),
                "import".to_string(),
                "run".to_string(),
            ]),
        );
    }
}
