#[cfg(feature = "editor-package-acacia-import-aseprite")]
fn project_with_aseprite_source(
    bytes: &[u8],
) -> (
    tempfile::TempDir,
    EditorState,
    acacia_import::ProjectImportService,
    String,
    PathBuf,
) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    crate::host::write_engine_packages(&project_dir, &["acacia-import-aseprite".to_string()])
        .unwrap();
    service.reload_importers().unwrap();
    let source_file = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();
    std::fs::write(&source_file, bytes).unwrap();
    register_project_asset(&service, &mut state, "assets/sprites/hero.aseprite").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/sprites/hero.aseprite")
        .expect("registered Aseprite source")
        .id
        .clone();
    (temp, state, service, asset_id, source_file)
}

#[cfg(feature = "editor-package-acacia-import-aseprite")]
#[test]
fn aseprite_registration_persists_catalog_default_settings() {
    let (temp, _state, service, asset_id, source_file) =
        project_with_aseprite_source(b"invalid-aseprite");
    assert_catalog_default_binding(
        &service,
        &temp.path().join("sample-project"),
        &asset_id,
        &source_file,
    );
}
