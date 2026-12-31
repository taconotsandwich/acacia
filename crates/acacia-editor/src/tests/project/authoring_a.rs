#[test]
fn delete_project_asset_removes_file_when_present() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
    std::fs::write(
        project_dir.join("assets/custom/player.node_asset"),
        "node_asset",
    )
    .unwrap();
    register_project_asset(&service, &mut state, "assets/custom/player.node_asset").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    delete_project_asset_journaled(&service, &mut state, &asset_id).unwrap();

    assert!(!project_dir.join("assets/custom/player.node_asset").exists());
    assert!(
        get_project_asset_by_path(&service, &state, "assets/custom/player.node_asset")
            .unwrap()
            .is_none()
    );
}

#[test]
fn delete_project_asset_removes_same_source_subassets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/multi.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "multi").unwrap();
    let mut registry = AssetRegistry::new();
    let catalog = test_importer_catalog("copy", "txt");
    let primary_id = catalog
        .register_imported_source(&mut registry, "assets/custom/multi.txt", "acacia.loader.text")
        .unwrap();
    registry
        .register_generated_subasset(primary_id, "child", "GeneratedText")
        .unwrap();
    write_test_registry(&project_dir, &registry);
    refresh_project_assets(&service, &mut state).unwrap();

    let operation =
        delete_project_asset_journaled(&service, &mut state, &primary_id.to_string()).unwrap();

    assert!(!asset_path.exists());
    assert!(!state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/multi.txt"));
    assert!(!state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/multi.txt#child"));

    operation.undo(&service).unwrap();
    let reopened_registry = read_test_registry(&project_dir);
    let paths = reopened_registry
        .all_entries()
        .iter()
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    assert!(asset_path.exists());
    assert!(paths.contains(&"assets/custom/multi.txt"));
    assert!(paths.contains(&"assets/custom/multi.txt#child"));
}

#[test]
fn create_project_script_asset_creates_file_and_registry_entry() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-script-cs");
    let (_, path) = create_project_script_asset(&service, &mut state, "PlayerController").unwrap();
    assert_eq!(path, "assets/scripts/csharp/PlayerController.cs");
    let script_path = project_dir.join(path);

    assert!(script_path.exists());
    assert!(std::fs::read_to_string(&script_path)
        .unwrap()
        .contains("class PlayerController"));
    assert!(state
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/scripts/csharp/PlayerController.cs"));
    assert!(state.snapshot().are_scripts_dirty);
}

#[test]
fn a_script_is_written_once_and_never_over_another() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    create_project_into_state(&mut EditorState::default(), &project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-script-cs");

    let path = write_project_script(&project_dir, "PlayerController.cs").unwrap();
    assert_eq!(path, "assets/scripts/csharp/PlayerController.cs");
    let script_path = project_dir.join(path);
    assert!(std::fs::read_to_string(&script_path)
        .unwrap()
        .contains("namespace SampleProject.Scripts;"));

    std::fs::write(&script_path, "edited").unwrap();
    assert!(matches!(
        write_project_script(&project_dir, "PlayerController"),
        Err(EditorProjectError::ScriptExists(existing)) if existing == script_path.display().to_string()
    ));
    assert_eq!(std::fs::read_to_string(&script_path).unwrap(), "edited");
}

#[test]
fn create_project_script_asset_rejects_rust_only_project_before_scaffolding() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let result = create_project_script_asset(&service, &mut state, "PlayerController");

    assert!(matches!(
        result,
        Err(EditorProjectError::EnginePackageDisabled("acacia-script-cs"))
    ));
    assert!(!project_dir.join("global.json").exists());
    assert!(!project_dir.join("assets/scripts/csharp").exists());
}

#[test]
fn create_project_script_asset_rejects_invalid_name() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let result = create_project_script_asset(&service, &mut state, "bad/name");

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidScriptName(_))
    ));
}

#[test]
fn create_project_script_asset_rejects_repeated_extension() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let result = create_project_script_asset(&service, &mut state, "Player.cs.cs");

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidScriptName(_))
    ));
    assert!(!project_dir.join("assets/scripts/csharp/Player.cs").exists());
}

#[test]
fn create_project_script_asset_rejects_csharp_keywords() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let result = create_project_script_asset(&service, &mut state, "class");

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidScriptName(_))
    ));
    assert!(!project_dir.join("assets/scripts/csharp/class.cs").exists());
}

#[test]
fn script_namespace_from_project_name_is_csharp_valid() {
    assert_eq!(project_script_namespace("123-project"), "Project123Project");
    assert_eq!(project_script_namespace("sample-project"), "SampleProject");
}

/// Create a project plus a single unlit material, returning the project dir,
/// state, project service, material asset id, and absolute material source file.
fn project_with_material() -> (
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
    let (_, (relative_path, asset_id)) =
        create_material_asset(&service, &mut state, "metal", [1.0, 1.0, 1.0, 1.0]).unwrap();
    let source_file = project_dir.join(&relative_path);
    assert!(source_file.exists());
    (temp, state, service, asset_id.to_string(), source_file)
}

#[test]
fn material_asset_exposes_editable_material_section() {
    let (_temp, state, _service, asset_id, _file) = project_with_material();
    let asset = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.id == asset_id)
        .cloned()
        .unwrap();
    let material_rows = asset
        .inspector_fields
        .iter()
        .filter(|field| field.group == "Material")
        .collect::<Vec<_>>();
    assert!(material_rows.iter().all(|field| field.editable));
    // Section group is "Material", NOT "Asset" (the shell auto-promotes "Asset").
    assert!(material_rows.iter().all(|field| field.group != "Asset"));
    let base_color = material_rows
        .iter()
        .find(|field| field.field_key == "base_color")
        .unwrap();
    assert_eq!(base_color.editor_kind, "color");
    assert_eq!(base_color.value, "1, 1, 1, 1");
    let albedo_texture = material_rows
        .iter()
        .find(|field| field.field_key == "albedo_texture")
        .unwrap();
    assert_eq!(albedo_texture.editor_kind, "asset");
    assert_eq!(albedo_texture.asset_type.as_deref(), Some("acacia.image.texture"));
}

#[test]
fn engine_clip_types_show_no_generic_data_rows() {
    use super::data_inspector::data_inspector_fields;
    use crate::data_fields::DataAssetManifest;

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    for (path, document) in [
        (
            "assets/sprites/idle.acaciadata",
            "type = \"acacia.animation2d.spriteanimationclip\"\n\
             schema = \"acacia.sprite_animation_clip\"\n\
             name = \"idle\"\n",
        ),
        (
            "assets/animations/idle.acaciadata",
            "type = \"acacia.animation3d.animationclip3d\"\n\
             schema = \"acacia.animation_clip_3d\"\n\
             duration = 2.5\n",
        ),
    ] {
        let source = project_dir.join(path);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, document).unwrap();
        let rows = data_inspector_fields(&project_dir, path, &DataAssetManifest::default());
        assert!(
            rows.is_empty(),
            "engine clip types must not show the generic Build Scripts data hint"
        );
    }
}

/// A new asset nothing can import leaves neither a file nor an asset, and a
/// file that is there already is kept.
#[test]
fn create_project_asset_leaves_nothing_behind_when_it_fails() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let path = "assets/custom/player.unknown";

    let error = create_project_asset(&service, &mut state, path, b"player").unwrap_err();

    assert!(matches!(error, EditorProjectError::Import(_)), "{error}");
    assert!(!project_dir.join(path).exists());
    assert!(read_test_registry(&project_dir).lookup_by_path(path).is_none());

    std::fs::create_dir_all(project_dir.join(path).parent().unwrap()).unwrap();
    std::fs::write(project_dir.join(path), "authored").unwrap();
    let error = create_project_asset(&service, &mut state, path, b"player").unwrap_err();

    assert!(matches!(error, EditorProjectError::AssetPathExists(_)), "{error}");
    assert_eq!(std::fs::read(project_dir.join(path)).unwrap(), b"authored");
}
