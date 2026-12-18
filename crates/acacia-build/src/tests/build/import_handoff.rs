use super::*;

#[test]
fn independent_cli_build_names_the_editor_holding_the_import_store() {
    let project = tempfile::tempdir().unwrap();
    let editor = acacia_asset::ProjectImportStore::acquire_write_fence(project.path()).unwrap();
    let error = ImportOutputIndex::load(project.path(), &test_target())
        .err()
        .expect("independent CLI must reject the active editor fence");
    let cli_error = cmd_build(
        project.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
    )
    .unwrap_err();
    drop(editor);

    for error in [error, cli_error] {
        assert!(
            matches!(
                error,
                BuildError::Assets(ref inner)
                    if matches!(
                        inner.as_ref(),
                        crate::error::AssetBuildError::ImportStore {
                            source: acacia_asset::AssetRegistryError::ImportWriteFenceBusy { path },
                            write_fence_busy: true,
                        } if path.file_name().and_then(|name| name.to_str()) == Some(".writer.lock")
                    )
            ),
            "unexpected error: {error:?}"
        );
    }
}
