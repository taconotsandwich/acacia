use super::*;

#[test]
fn independent_cli_build_names_the_editor_holding_the_import_store() {
    let project = tempfile::tempdir().unwrap();
    let editor = acacia_asset::ProjectImportStore::acquire_write_fence(project.path()).unwrap();
    let error = ImportOutputIndex::load(project.path(), &test_target())
        .err()
        .expect("independent CLI must reject the active editor fence")
        .to_string();
    let cli_error = cmd_build(
        project.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        ImportRole::Client,
    )
    .unwrap_err()
    .to_string();
    drop(editor);

    for error in [error, cli_error] {
        assert!(error.contains("editor"), "{error}");
        assert!(error.contains("Build panel"), "{error}");
        assert!(error.contains(".writer.lock"), "{error}");
    }
}
