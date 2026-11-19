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

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn parse_timeline_tracks_clip_count_matches_surfaced_clips() {
    // A hand-edited document may put non-table junk into a `clips` array. The
    // per-track badge must count only the clips actually surfaced, so the
    // gutter count never disagrees with the clip list or inspector total.
    let table = toml::from_str::<acacia_binary::Table>(
        "duration = 1.0\n\
         [[tracks]]\n\
         id = \"t0\"\n\
         clips = [ { id = \"c0\", start = 0.0, duration = 0.5 }, 7, \"junk\" ]\n",
    )
    .unwrap();

    let (tracks, clips) = parse_timeline_tracks(&table);

    assert_eq!(tracks.len(), 1);
    assert_eq!(clips.len(), 1, "only the one valid table clip is surfaced");
    assert_eq!(
        tracks[0].clip_count,
        clips.len(),
        "badge count must match the surfaced clip list, ignoring non-table junk"
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_inspector_duration_preserves_authored_precision() {
    // The inspector formats the duration from f64 so the displayed value
    // matches the value authored on disk; an f32 round-trip would truncate
    // 1234.5678 to 1234.5677.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path = "assets/timelines/Precise.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, "type = \"TimelineAsset\"\nduration = 1234.5678\n").unwrap();
    import_project_asset(&service, &mut state, relative_path, false).unwrap();

    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == relative_path)
        .unwrap();
    let duration = asset
        .inspector_fields
        .iter()
        .find(|field| field.group == "Timeline" && field.field_key == "duration")
        .unwrap();
    assert_eq!(duration.value, "1234.5678");
}

/// Create a project plus an empty timeline asset, returning its service, asset
/// id, and absolute source path for the structural-edit tests.
#[cfg(feature = "editor-package-acacia-timeline")]
fn project_with_empty_timeline() -> (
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
    let relative_path = create_timeline_asset(&service, &mut state, "Edit", 10.0).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .unwrap()
        .id
        .clone();
    let source_file = project_dir.join(&relative_path);
    (temp, state, service, asset_id, source_file)
}

/// Re-read a timeline source file and parse its tracks/clips, the same view
/// the panel and inspector see.
#[cfg(feature = "editor-package-acacia-timeline")]
fn read_timeline_tracks(source_file: &Path) -> (Vec<TimelineTrackView>, Vec<TimelineClipView>) {
    let text = std::fs::read_to_string(source_file).unwrap();
    let table = toml::from_str::<acacia_binary::Table>(&text).unwrap();
    parse_timeline_tracks(&table)
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn sample_timeline_table_evaluates_transform_position_curve() {
    let document = r#"
type = "TimelineAsset"
schema = "acacia.timeline.v1"
duration = 4.0
bindings = [{ id = "Cube", kind = "Entity", required = true }]

[[tracks]]
id = "t-pos"
name = "Move"
type = "TransformPosition"
binding = "Cube"

[[tracks.clips]]
id = "c0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 2.0, 0.0] }]
"#;
    let table = toml::from_str::<acacia_binary::Table>(document).unwrap();

    // Midpoint of the clip: half-way up the linear +Y ramp.
    let middle = sample_timeline_table(&table, 2.0);
    assert_eq!(middle.len(), 1);
    assert_eq!(middle[0].node, "Cube");
    match &middle[0].value {
        TimelineSampleValue::Position(position) => {
            assert!(
                (position[1] - 1.0).abs() < 1e-5,
                "y at t=2 is {}",
                position[1]
            );
            assert!(position[0].abs() < 1e-5 && position[2].abs() < 1e-5);
        }
        other => panic!("expected a position sample, got {other:?}"),
    }

    // Clip start: the authored rest pose (keyframe 0).
    match sample_timeline_table(&table, 0.0).as_slice() {
        [edit] => match &edit.value {
            TimelineSampleValue::Position(position) => assert!(position[1].abs() < 1e-5),
            other => panic!("expected a position sample, got {other:?}"),
        },
        other => panic!("expected one edit at t=0, got {}", other.len()),
    }

    // The clip span is half-open `[0, 4)`: at and past its end no clip is
    // active, so the node keeps its authored value (no edit emitted).
    assert!(sample_timeline_table(&table, 4.0).is_empty());
    assert!(sample_timeline_table(&table, 9.0).is_empty());
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn sample_timeline_table_skips_muted_and_unbound_tracks() {
    let document = r#"
type = "TimelineAsset"
schema = "acacia.timeline.v1"
duration = 2.0

[[tracks]]
id = "t-muted"
name = "Muted"
type = "TransformPosition"
binding = "Cube"
muted = true

[[tracks.clips]]
id = "c0"
start = 0.0
duration = 2.0
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 2.0, value = [1.0, 0.0, 0.0] }]

[[tracks]]
id = "t-unbound"
name = "Unbound"
type = "TransformScale"

[[tracks.clips]]
id = "c1"
start = 0.0
duration = 2.0
keyframes = [{ time = 0.0, value = [1.0, 1.0, 1.0] }, { time = 2.0, value = [2.0, 2.0, 2.0] }]
"#;
    let table = toml::from_str::<acacia_binary::Table>(document).unwrap();
    assert!(
        sample_timeline_table(&table, 1.0).is_empty(),
        "a muted track and a binding-less track produce no preview edits"
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn sample_timeline_table_evaluates_rotation_quaternion() {
    let document = r#"
type = "TimelineAsset"
schema = "acacia.timeline.v1"
duration = 2.0

[[tracks]]
id = "t-rot"
name = "Spin"
type = "TransformRotation"
binding = "Cube"

[[tracks.clips]]
id = "c0"
start = 0.0
duration = 2.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0, 1.0] }, { time = 2.0, value = [0.0, 0.0, 0.0, 1.0] }]
"#;
    let table = toml::from_str::<acacia_binary::Table>(document).unwrap();
    match sample_timeline_table(&table, 1.0).as_slice() {
        [edit] => match &edit.value {
            // Identity-to-identity slerp stays a unit quaternion at w = 1.
            TimelineSampleValue::Rotation(rotation) => {
                assert!((rotation[3] - 1.0).abs() < 1e-5, "w is {}", rotation[3]);
            }
            other => panic!("expected a rotation sample, got {other:?}"),
        },
        other => panic!("expected one rotation edit, got {}", other.len()),
    }
}
