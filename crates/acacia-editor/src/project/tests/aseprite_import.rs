#[cfg(feature = "editor-package-acacia-import-aseprite")]
fn project_with_aseprite_source(bytes: &[u8]) -> (tempfile::TempDir, EditorState, String, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    crate::host::write_engine_packages(&project_dir, &["acacia-import-aseprite".to_string()])
        .unwrap();
    let source_file = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();
    std::fs::write(&source_file, bytes).unwrap();
    register_project_asset(&mut state, "assets/sprites/hero.aseprite").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/sprites/hero.aseprite")
        .expect("registered Aseprite source")
        .id
        .clone();
    (temp, state, asset_id, source_file)
}

#[cfg(feature = "editor-package-acacia-import-aseprite")]
#[test]
fn aseprite_asset_exposes_only_aseprite_import_settings() {
    let (_temp, state, asset_id, source_file) = project_with_aseprite_source(b"invalid-aseprite");
    let rows = import_rows(&state, &asset_id);
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows.iter()
            .map(|field| field.field_key.as_str())
            .collect::<Vec<_>>(),
        vec!["pixels_per_unit", "atlas_padding", "filter", "wrap"]
    );
    assert!(!source_file
        .with_file_name("hero.aseprite.spriteimport")
        .exists());
}

#[cfg(feature = "editor-package-acacia-import-aseprite")]
#[test]
fn failed_aseprite_settings_reimport_restores_the_sidecar() {
    let (_temp, mut state, asset_id, source_file) =
        project_with_aseprite_source(b"invalid-aseprite");
    let sidecar = source_file.with_file_name("hero.aseprite.asepriteimport");

    assert!(
        set_project_asset_field_journaled(&mut state, &asset_id, "atlas_padding", "4").is_err()
    );
    assert!(!sidecar.exists());

    let before = toml::to_string(&acacia_aseprite::AsepriteImportSettings::default())
        .expect("serialize Aseprite settings")
        .into_bytes();
    std::fs::write(&sidecar, &before).unwrap();
    assert!(
        set_project_asset_field_journaled(&mut state, &asset_id, "pixels_per_unit", "64").is_err()
    );
    assert_eq!(std::fs::read(&sidecar).unwrap(), before);
}
