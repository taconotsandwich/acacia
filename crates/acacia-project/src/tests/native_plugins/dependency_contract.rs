use super::*;

#[test]
fn importer_with_private_search_path_is_rejected_before_publication() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-importer");
    std::fs::write(
        project.path().join("plugins/sample/build.rs"),
        "fn main() { println!(\"cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN\"); }\n",
    )
    .unwrap();
    let manifest = importer_manifest("sample = { path = 'plugins/sample', importers = true }");
    let error = prepare_host_importer_artifacts(
        project.path(),
        &manifest,
        HostPluginRole::Client,
        None,
        &|| false,
    )
    .unwrap_err();
    assert!(
        matches!(&error, NativePluginError::UnsupportedImporterDependencies { plugin, .. } if plugin == "sample"),
        "{error}"
    );
    assert!(error.to_string().contains("$ORIGIN"));
    assert!(
        !acacia_paths::project_cache_dir(project.path())
            .join("native-importers/sample/artifacts")
            .exists()
    );
}
