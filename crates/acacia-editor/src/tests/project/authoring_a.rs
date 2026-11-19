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

    delete_project_asset(&service, &mut state, &asset_id).unwrap();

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
    let catalog = test_importer_catalog("copy", "txt", ImportStage::Source);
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
    create_project_script_asset(&service, &mut state, "PlayerController").unwrap();
    let script_path = project_dir.join("assets/scripts/csharp/PlayerController.cs");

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
#[cfg(feature = "editor-package-acacia-rendering")]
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
    let (relative_path, asset_id) =
        create_material_asset(&service, &mut state, "metal", [1.0, 1.0, 1.0, 1.0]).unwrap();
    let source_file = project_dir.join(&relative_path);
    assert!(source_file.exists());
    (temp, state, service, asset_id.to_string(), source_file)
}

#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn material_asset_exposes_editable_material_section() {
    let (_temp, state, _service, asset_id, _file) = project_with_material();
    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.id == asset_id)
        .unwrap();
    let material_rows = asset
        .inspector_fields
        .iter()
        .filter(|field| field.group == "Material")
        .collect::<Vec<_>>();
    // One editable row per unlit descriptor field.
    assert_eq!(material_rows.len(), 5);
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

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn create_timeline_asset_exposes_timeline_inspector_section() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = create_timeline_asset(&service, &mut state, "Opening", 8.5).unwrap();
    assert_eq!(relative_path, "assets/timelines/Opening.acaciadata");
    let source = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
    assert!(source.contains("type = \"TimelineAsset\""));
    assert!(source.contains("duration = 8.5"));

    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == relative_path)
        .unwrap();
    assert_eq!(asset.kind, "TimelineAsset");
    let rows = asset
        .inspector_fields
        .iter()
        .filter(|field| field.group == "Timeline")
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 6);
    let duration = rows
        .iter()
        .find(|field| field.field_key == "duration")
        .unwrap();
    assert!(duration.editable);
    assert_eq!(duration.value, "8.5");
}

#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn sprite_animation_clip_asset_exposes_engine_clip_section_not_data_hint() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let asset_path = project_dir.join("assets/sprites/idle.acaciadata");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(
        &asset_path,
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         name = \"idle\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle0\"\n\
         duration = 0.125\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle1\"\n\
         duration = 0.25\n",
    )
    .unwrap();

    let clip_rows = animation_clip_inspector_fields(&project_dir, "assets/sprites/idle.acaciadata");
    assert_eq!(
        clip_rows
            .iter()
            .find(|field| field.name == "Status")
            .unwrap()
            .value,
        "Sprite clip"
    );
    assert_eq!(
        clip_rows
            .iter()
            .find(|field| field.name == "Frames")
            .unwrap()
            .value,
        "2"
    );
    assert_eq!(
        clip_rows
            .iter()
            .find(|field| field.name == "Duration")
            .unwrap()
            .value,
        "0.375 s"
    );
    assert_eq!(
        clip_rows
            .iter()
            .find(|field| field.name == "Repeat Count")
            .unwrap()
            .value,
        "0"
    );
    assert!(clip_rows.iter().any(|field| {
        field.name == "Frame 1" && field.value == "assets/sprites/hero.png#sprite/idle1 (0.25 s)"
    }));

    let data_rows = data_inspector_fields(
        &project_dir,
        "assets/sprites/idle.acaciadata",
        &DataAssetManifest::default(),
    );
    assert!(
        data_rows.is_empty(),
        "engine clip types must not show the generic Build Scripts data hint"
    );
}

#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn animation_clip3d_asset_exposes_engine_clip_section() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let asset_path = project_dir.join("assets/animations/idle.acaciadata");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(
        &asset_path,
        "type = \"acacia.animation3d.animationclip3d\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = 2.5\n\
         sample_rate = 24.0\n\
         loop_mode = \"Once\"\n",
    )
    .unwrap();

    let rows = animation_clip_inspector_fields(&project_dir, "assets/animations/idle.acaciadata");
    assert_eq!(
        rows.iter()
            .find(|field| field.name == "Status")
            .unwrap()
            .value,
        "Editable animation clip"
    );
    assert_eq!(
        rows.iter()
            .find(|field| field.name == "Duration")
            .unwrap()
            .value,
        "2.5 s"
    );
    assert_eq!(
        rows.iter()
            .find(|field| field.name == "Sample Rate")
            .unwrap()
            .value,
        "24 Hz"
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn set_timeline_duration_rewrites_timeline_file() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let relative_path = create_timeline_asset(&service, &mut state, "Opening", 2.0).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .unwrap()
        .id
        .clone();

    set_project_asset_field_journaled(&service, &mut state, &asset_id, "duration", "12.25")
        .unwrap();

    let source = std::fs::read_to_string(project_dir.join(relative_path)).unwrap();
    assert!(source.contains("duration = 12.25"));
    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.id == asset_id)
        .unwrap();
    let duration = asset
        .inspector_fields
        .iter()
        .find(|field| field.group == "Timeline" && field.field_key == "duration")
        .unwrap();
    assert_eq!(duration.value, "12.25");
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn selected_timeline_view_parses_tracks_and_clips() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    // No asset selected -> the Timeline panel shows its empty state.
    assert!(selected_timeline_view(&state).is_none());

    // Author a timeline `.acaciadata` with one muted track carrying two clips,
    // then import and select it.
    let relative_path = "assets/timelines/Shot.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"TimelineAsset\"\n\
         duration = 4.0\n\n\
         [[tracks]]\n\
         id = \"t0\"\n\
         name = \"Hero Move\"\n\
         type = \"TransformPosition\"\n\
         binding = \"Hero\"\n\
         muted = true\n\n\
         [[tracks.clips]]\n\
         id = \"c0\"\n\
         start = 0.5\n\
         duration = 1.5\n\n\
         [[tracks.clips]]\n\
         id = \"c1\"\n\
         start = 2.0\n\
         duration = 1.0\n",
    )
    .unwrap();
    let asset_id = import_project_asset(&service, &mut state, relative_path, false).unwrap();
    state.select_asset(&asset_id.to_string());

    let view = selected_timeline_view(&state).expect("selected timeline view");
    assert_eq!(view.asset_name, "Shot.acaciadata");
    assert_eq!(view.context_label, "Timeline Asset");
    assert!(view.editable);
    assert_eq!(view.duration, 4.0);
    assert_eq!(view.tracks.len(), 1);
    assert_eq!(view.tracks[0].id, "t0");
    assert_eq!(view.tracks[0].name, "Hero Move");
    assert_eq!(view.tracks[0].type_name, "TransformPosition");
    assert_eq!(view.tracks[0].binding, "Hero");
    assert_eq!(view.tracks[0].binding_label, "Bound: Hero");
    assert!(view.tracks[0].muted);
    assert!(!view.tracks[0].locked);
    assert_eq!(view.tracks[0].clip_count, 2);
    assert_eq!(view.clips.len(), 2);
    assert_eq!(view.clips[0].id, "c0");
    assert_eq!(view.clips[0].track_id, "t0");
    assert_eq!(view.clips[0].start, 0.5);
    assert_eq!(view.clips[0].duration, 1.5);
    assert_eq!(view.clips[1].id, "c1");
    assert_eq!(view.clips[1].start, 2.0);
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn selected_timeline_view_ignores_animation_clip3d() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path =
        create_animation_clip_asset(&service, &mut state, "Idle", 2.5, 24.0).unwrap();
    let asset_id = get_project_asset_by_path(&service, &state, &relative_path)
        .expect("asset lookup succeeds")
        .expect("registered animation clip asset")
        .id;
    state.select_asset(&asset_id);

    assert!(
        selected_timeline_view(&state).is_none(),
        "animation clips must not open as fake Timeline sequences"
    );
}

#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn selected_animation_view_opens_empty_animation_clip3d() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path =
        create_animation_clip_asset(&service, &mut state, "Idle", 2.5, 24.0).unwrap();
    let asset_id = get_project_asset_by_path(&service, &state, &relative_path)
        .expect("asset lookup succeeds")
        .expect("registered animation clip asset")
        .id;
    state.select_asset(&asset_id);

    let view = selected_animation_view(&state).expect("animation clip view");
    assert_eq!(view.asset_name, "Idle.acaciadata");
    assert_eq!(view.context_label, "Animation Clip3D");
    assert!(view.editable);
    assert_eq!(view.duration, 2.5);
    assert!(view.status_label.contains("0 bone tracks"));
    assert_eq!(view.sample_rate, 24.0);
    assert_eq!(view.clip_kind, "acacia.animation3d.animationclip3d");
    assert_eq!(view.lanes.len(), 2);
    assert_eq!(view.lanes[0].group, "Skeleton");
    assert_eq!(view.lanes[0].name, "Bone Tracks");
    assert!(view.lanes[0].keys.is_empty());
    assert_eq!(view.lanes[1].group, "Curves");
}

#[cfg(feature = "editor-package-acacia-animation3d")]
#[test]
fn selected_animation_view_opens_animation_clip3d_curve_keys() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-animation3d");
    service.reload_importers().unwrap();

    let relative_path = "assets/animations/Move.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"acacia.animation3d.animationclip3d\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = 1.0\n\
         sample_rate = 30.0\n\
         loop_mode = \"Loop\"\n\n\
         [[tracks]]\n\
         bone_index = 0\n\n\
         [tracks.translations]\n\
         interpolation = \"Linear\"\n\n\
         [[tracks.translations.keyframes]]\n\
         time = 0.0\n\
         value = [0.0, 0.0, 0.0]\n\n\
         [[tracks.translations.keyframes]]\n\
         time = 1.0\n\
         value = [2.0, 0.0, 0.0]\n\n\
         [tracks.rotations]\n\
         interpolation = \"Linear\"\n\n\
         [[tracks.rotations.keyframes]]\n\
         time = 0.0\n\
         value = [0.0, 0.0, 0.0, 1.0]\n\n\
         [[tracks.rotations.keyframes]]\n\
         time = 1.0\n\
         value = [0.0, 0.0, 0.7071068, 0.7071068]\n\n\
         [tracks.scales]\n\
         interpolation = \"Step\"\n\n\
         [[tracks.scales.keyframes]]\n\
         time = 0.0\n\
         value = [1.0, 1.0, 1.0]\n\n\
         [[tracks.scales.keyframes]]\n\
         time = 1.0\n\
         value = [1.5, 1.5, 1.5]\n\n\
         [[morph_tracks]]\n\
         target_name = \"Smile\"\n\n\
         [morph_tracks.weights]\n\
         interpolation = \"Linear\"\n\n\
         [[morph_tracks.weights.keyframes]]\n\
         time = 0.0\n\
         value = 0.0\n\n\
         [[morph_tracks.weights.keyframes]]\n\
         time = 1.0\n\
         value = 1.0\n",
    )
    .unwrap();
    let asset_id = import_project_asset(&service, &mut state, relative_path, false).unwrap();
    state.select_asset(&asset_id.to_string());

    let view = selected_animation_view(&state).expect("animation clip view");
    assert_eq!(view.context_label, "Animation Clip3D");
    assert!(view.editable);
    assert_eq!(view.lanes.len(), 4);
    assert_eq!(view.lanes[0].group, "Bone 0");
    assert_eq!(view.lanes[0].name, "Translation");
    assert_eq!(view.lanes[0].value_kind, "Vec3Curve");
    assert_eq!(view.lanes[0].summary, "2 keys");
    assert_eq!(view.lanes[0].keys[1].time, 1.0);
    assert_eq!(view.lanes[0].keys[1].value, "[2, 0, 0]");
    assert_eq!(view.lanes[3].group, "Morph Targets");
    assert_eq!(view.lanes[3].name, "Smile");
    assert_eq!(view.lanes[3].keys[1].value, "1");
    assert!(view.status_label.contains("8 keys"));
}
