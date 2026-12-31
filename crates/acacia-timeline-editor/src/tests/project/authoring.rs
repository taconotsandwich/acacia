#[test]
fn create_timeline_asset_exposes_timeline_inspector_section() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let (_, relative_path) = create_timeline_asset(&service, &mut state, "Opening", 8.5).unwrap();
    assert_eq!(relative_path, "assets/timelines/Opening.acaciadata");
    let source = std::fs::read_to_string(project_dir.join(&relative_path)).unwrap();
    assert!(source.contains("type = \"acacia.timeline.timeline\""));
    assert!(source.contains("duration = 8.5"));

    let asset = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .cloned()
        .unwrap();
    assert_eq!(asset.kind, "acacia.timeline.timeline");
    let rows = asset
        .inspector_fields
        .iter()
        .filter(|field| field.group == "Timeline")
        .collect::<Vec<_>>();
    let duration = rows.iter().find(|field| field.field_key == "duration").unwrap();
    assert!(duration.editable);
    assert_eq!(duration.value, "8.5");
}

#[test]
fn set_timeline_duration_rewrites_timeline_file() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let (_, relative_path) = create_timeline_asset(&service, &mut state, "Opening", 2.0).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .unwrap()
        .id
        .clone();

    set_project_asset_field_journaled(&service, &mut state, &asset_id, "duration", "12.25").unwrap();

    let source = std::fs::read_to_string(project_dir.join(relative_path)).unwrap();
    assert!(source.contains("duration = 12.25"));
    let asset = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.id == asset_id)
        .cloned()
        .unwrap();
    let duration = asset
        .inspector_fields
        .iter()
        .find(|field| field.group == "Timeline" && field.field_key == "duration")
        .unwrap();
    assert_eq!(duration.value, "12.25");
}

#[test]
fn selected_timeline_view_parses_tracks_and_clips() {
    crate::initialize_editor_registry();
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
        "type = \"acacia.timeline.timeline\"\n\
         duration = 4.0\n\n\
         [[tracks]]\n\
         id = \"t0\"\n\
         name = \"Hero Move\"\n\
         type = \"Transform3DPosition\"\n\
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
    assert_eq!(view.tracks[0].type_name, "Transform3DPosition");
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

#[test]
fn timeline_inspector_duration_preserves_authored_precision() {
    crate::initialize_editor_registry();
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
    std::fs::write(&source, "type = \"acacia.timeline.timeline\"\nduration = 1234.5678\n").unwrap();
    import_project_asset(&service, &mut state, relative_path, false).unwrap();

    let asset = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .cloned()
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
fn project_with_empty_timeline() -> (
    tempfile::TempDir,
    EditorState,
    acacia_import::ProjectImportService,
    String,
    PathBuf,
) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let (_, relative_path) = create_timeline_asset(&service, &mut state, "Edit", 10.0).unwrap();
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
fn read_timeline_tracks(source_file: &Path) -> (Vec<TimelineTrackView>, Vec<TimelineClipView>) {
    let text = std::fs::read_to_string(source_file).unwrap();
    let table = toml::from_str::<acacia_binary::Table>(&text).unwrap();
    parse_timeline_tracks(&table)
}

#[test]
fn sample_timeline_table_evaluates_transform_position_curve() {
    let document = r#"
type = "acacia.timeline.timeline"
schema = "acacia.timeline"
duration = 4.0
bindings = [{ id = "Cube", kind = "Entity", required = true }]

[[tracks]]
id = "t-pos"
name = "Move"
type = "Transform3DPosition"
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
            assert!((position[1] - 1.0).abs() < 1e-5, "y at t=2 is {}", position[1]);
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

#[test]
fn sample_timeline_table_skips_muted_and_unbound_tracks() {
    let document = r#"
type = "acacia.timeline.timeline"
schema = "acacia.timeline"
duration = 2.0

[[tracks]]
id = "t-muted"
name = "Muted"
type = "Transform3DPosition"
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
type = "Transform3DScale"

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

#[test]
fn sample_timeline_table_evaluates_rotation_quaternion() {
    let document = r#"
type = "acacia.timeline.timeline"
schema = "acacia.timeline"
duration = 2.0

[[tracks]]
id = "t-rot"
name = "Spin"
type = "Transform3DRotation"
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
