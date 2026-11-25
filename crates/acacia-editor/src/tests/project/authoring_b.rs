#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn selected_animation_view_opens_sprite_animation_clip_frames() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, _service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/sprites/idle.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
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
    state.set_assets(vec![AssetEntry::new(
        "idle-clip",
        "idle.acaciadata",
        "acacia.animation2d.spriteanimationclip",
        "assets/sprites/idle.acaciadata",
    )
    .with_data_type_name("acacia.animation2d.spriteanimationclip")]);
    state.select_asset("idle-clip");

    let view = selected_animation_view(&state).expect("animation clip view");
    assert_eq!(view.asset_name, "idle.acaciadata");
    assert_eq!(view.context_label, "Sprite Animation Clip");
    assert!(view.editable);
    assert_eq!(view.duration, 0.375);
    assert_eq!(view.frame_duration, 0.0);
    assert_eq!(view.repeat_count, "0");
    assert!(view.loop_mode.is_empty());
    assert_eq!(view.direction, "forward");
    assert_eq!(view.clip_kind, "acacia.animation2d.spriteanimationclip");
    assert_eq!(view.lanes.len(), 1);
    assert_eq!(view.lanes[0].group, "SpriteRenderer");
    assert_eq!(view.lanes[0].name, "Sprite");
    assert_eq!(view.lanes[0].keys.len(), 2);
    assert_eq!(
        view.lanes[0].keys[0].source,
        "assets/sprites/hero.png#sprite/idle0"
    );
    assert_eq!(view.lanes[0].keys[0].value, "idle0");
    assert_eq!(view.lanes[0].keys[0].time, 0.0);
    assert_eq!(view.lanes[0].keys[1].time, 0.125);
    assert_eq!(view.lanes[0].keys[1].duration, 0.25);
}

#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn sprite_animation_clip_sample_rate_edit_rewrites_all_frame_durations() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/sprites/idle.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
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
    let mut registry = AssetRegistry::new();
    let asset_id = test_importer_catalog("acaciadata", "acaciadata", ImportStage::Aggregate)
        .register_imported_source(
            &mut registry,
            relative_path,
            SPRITE_ANIMATION_CLIP_DATA_TYPE,
        )
        .unwrap()
        .to_string();
    write_test_registry(&project_dir, &registry);
    state.set_assets(load_asset_registry(&service, &project_dir).unwrap());
    state.select_asset(&asset_id);

    let operation = sprite_animation_clip_set_sample_rate(&service, &mut state, &asset_id, "10")
        .expect("edit clip fps");

    assert!(operation.has_effect());
    let text = std::fs::read_to_string(&source).unwrap();
    assert_eq!(text.matches("duration = 0.1").count(), 2);
    let view = selected_animation_view(&state).expect("animation view after edit");
    assert_eq!(view.sample_rate, 10.0);
    assert_eq!(view.lanes[0].keys[1].time, 0.1);
}

#[cfg(feature = "editor-package-acacia-animation3d")]
#[test]
fn animation_clip3d_sample_rate_edit_rewrites_sample_rate() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-animation3d");
    service.reload_importers().unwrap();

    let relative_path =
        create_animation_clip_asset(&service, &mut state, "Idle", 2.5, 24.0).unwrap();
    let asset_id = get_project_asset_by_path(&service, &state, &relative_path)
        .expect("asset lookup succeeds")
        .expect("registered animation clip asset")
        .id;
    state.select_asset(&asset_id);

    let operation = animation_clip3d_set_sample_rate(&service, &mut state, &asset_id, "60")
        .expect("edit clip hz");

    assert!(operation.has_effect());
    let text = std::fs::read_to_string(project_dir.join(relative_path)).unwrap();
    assert!(text.contains("sample_rate = 60.0"));
    let view = selected_animation_view(&state).expect("animation view after edit");
    assert_eq!(view.sample_rate, 60.0);
}

#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn animation_clip3d_sample_rate_edit_rolls_back_when_reimport_fails() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/animations/broken.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"acacia.animation3d.animationclip3d\"\n\
         schema = \"acacia.animation_clip_3d.v1\"\n\
         duration = 1.0\n\
         sample_rate = 24.0\n\
         loop_mode = \"Loop\"\n\n\
         [[tracks]]\n\
         bone_index = 0\n\n\
         [tracks.translations]\n\
         interpolation = \"Linear\"\n\n\
         [[tracks.translations.keyframes]]\n\
         time = 0.0\n\
         value = [0.0, 0.0, 0.0]\n",
    )
    .unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = test_importer_catalog("acaciadata", "acaciadata", ImportStage::Aggregate)
        .register_imported_source(&mut registry, relative_path, ANIMATION_CLIP_3D_DATA_TYPE)
        .unwrap()
        .to_string();
    write_test_registry(&project_dir, &registry);
    state.set_assets(load_asset_registry(&service, &project_dir).unwrap());

    let err = animation_clip3d_set_sample_rate(&service, &mut state, &asset_id, "60").unwrap_err();

    let EditorProjectError::Import(failure) = err else {
        panic!("reimport failure must preserve the structured import failure");
    };
    assert_eq!(
        failure.phase(),
        acacia_import::ImportFailurePhase::Execution
    );
    assert_eq!(
        failure.kind(),
        acacia_import::ImportFailureKind::ImporterRejected
    );
    let canonical_source = source.canonicalize().unwrap();
    assert!(
        matches!(
            failure.context(),
            acacia_import::ImportFailureContext::Action { source_path, .. }
                if source_path == &canonical_source.to_string_lossy()
        ),
        "unexpected import failure context: {:?}",
        failure.context()
    );
    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains("sample_rate = 24.0"));
    assert!(!text.contains("sample_rate = 60.0"));
}

#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn sprite_animation_clip_key_duration_edit_rewrites_frame_table() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/sprites/idle.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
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
         duration = 0.125\n",
    )
    .unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = test_importer_catalog("acaciadata", "acaciadata", ImportStage::Aggregate)
        .register_imported_source(
            &mut registry,
            relative_path,
            SPRITE_ANIMATION_CLIP_DATA_TYPE,
        )
        .unwrap()
        .to_string();
    write_test_registry(&project_dir, &registry);
    state.set_assets(load_asset_registry(&service, &project_dir).unwrap());
    state.select_asset(&asset_id);

    let operation =
        sprite_animation_clip_set_key_duration(&service, &mut state, &asset_id, 1, "0.25")
            .expect("edit key duration");

    assert!(operation.has_effect());
    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains("duration = 0.25"));
    let view = selected_animation_view(&state).expect("animation view after edit");
    assert_eq!(view.lanes[0].keys[1].duration, 0.25);
    assert_eq!(view.duration, 0.375);
}

#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn sprite_animation_clip_timing_edits_reject_invalid_values() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/sprites/idle.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         name = \"idle\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/hero.png#sprite/idle0\"\n\
         duration = 0.125\n",
    )
    .unwrap();
    let mut registry = AssetRegistry::new();
    let asset_id = test_importer_catalog("acaciadata", "acaciadata", ImportStage::Aggregate)
        .register_imported_source(
            &mut registry,
            relative_path,
            SPRITE_ANIMATION_CLIP_DATA_TYPE,
        )
        .unwrap()
        .to_string();
    write_test_registry(&project_dir, &registry);
    state.set_assets(load_asset_registry(&service, &project_dir).unwrap());

    let fps_err =
        sprite_animation_clip_set_sample_rate(&service, &mut state, &asset_id, "0").unwrap_err();
    assert!(matches!(
        fps_err,
        EditorProjectError::InvalidAnimationClipEdit(_)
    ));
    let key_err = sprite_animation_clip_set_key_duration(&service, &mut state, &asset_id, 4, "0.1")
        .unwrap_err();
    assert!(matches!(
        key_err,
        EditorProjectError::InvalidAnimationClipEdit(_)
    ));
    let duration_err =
        sprite_animation_clip_set_key_duration(&service, &mut state, &asset_id, 0, "-1")
            .unwrap_err();
    assert!(matches!(
        duration_err,
        EditorProjectError::InvalidAnimationClipEdit(_)
    ));
}

#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn selected_animation_view_opens_animator2d_bound_clip_from_node_selection() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, _service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/sprites/goblin__idle_down.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         name = \"goblin_idle_down\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/goblin.png#sprite/idle_down_0\"\n\
         duration = 0.125\n\n\
         [[frames]]\n\
         sprite = \"assets/sprites/goblin.png#sprite/idle_down_1\"\n\
         duration = 0.125\n",
    )
    .unwrap();
    state.set_assets(vec![AssetEntry::new(
        "idle-clip",
        "goblin__idle_down.acaciadata",
        "acacia.animation2d.spriteanimationclip",
        "assets/sprites/goblin__idle_down.acaciadata",
    )
    .with_data_type_name("acacia.animation2d.spriteanimationclip")]);

    let mut animator = acacia_binary::Table::new();
    animator.insert(
        "Clip".to_string(),
        acacia_binary::Value::String("idle-clip".to_string()),
    );
    let mut node = Node::new_with_dimension("goblin-node", "goblin_24153", NodeDimension::D2);
    node.components.insert(
        "Animator2D".to_string(),
        acacia_binary::Value::Table(animator),
    );
    state.set_nodes(vec![node]);
    state.select_node("goblin-node");

    let view = selected_animation_view(&state).expect("node-bound animation view");
    assert_eq!(view.asset_id, "idle-clip");
    assert_eq!(view.asset_name, "goblin__idle_down.acaciadata");
    assert_eq!(view.context_label, "Animator2D: goblin_24153");
    assert_eq!(view.status_label, "Node-bound sprite clip · 2 keys");
    assert!(!view.editable);
    assert_eq!(view.lanes.len(), 1);
    assert_eq!(view.lanes[0].name, "Sprite");
    assert_eq!(view.lanes[0].keys.len(), 2);
    assert_eq!(
        view.lanes[0].keys[0].source,
        "assets/sprites/goblin.png#sprite/idle_down_0"
    );
    assert_eq!(view.lanes[0].keys[0].value, "idle_down_0");
}

#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn selected_animation_view_reports_missing_animator2d_clip_asset() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, _service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let mut animator = acacia_binary::Table::new();
    animator.insert(
        "Clip".to_string(),
        acacia_binary::Value::String("missing-clip".to_string()),
    );
    let mut node = Node::new_with_dimension("goblin-node", "goblin_24153", NodeDimension::D2);
    node.components.insert(
        "Animator2D".to_string(),
        acacia_binary::Value::Table(animator),
    );
    state.set_nodes(vec![node]);
    state.select_node("goblin-node");

    let view = selected_animation_view(&state).expect("missing clip view");
    assert_eq!(view.asset_id, "missing-clip");
    assert_eq!(view.asset_name, "goblin_24153");
    assert_eq!(view.context_label, "Animator2D");
    assert!(view
        .status_label
        .contains("Animator2D clip asset not found: missing-clip"));
    assert!(view.lanes.is_empty());
}
