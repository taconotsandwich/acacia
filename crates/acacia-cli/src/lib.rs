pub mod error;
pub mod manifest;
pub mod merge_tool;
pub mod migrate;
pub mod new_project;
pub mod pkg;

#[cfg(test)]
mod tests {
    #[test]
    fn build_validation_is_owned_by_build_crate() {
        let manifest = include_str!("../Cargo.toml");

        assert!(
            manifest.contains("build = [\"dep:acacia-build\"]"),
            "CLI build feature should depend on the build crate only"
        );
        assert!(
            !manifest.contains("acacia-core =") && !manifest.contains("acacia-loader ="),
            "CLI must not own build validation dependencies directly"
        );
    }
}
