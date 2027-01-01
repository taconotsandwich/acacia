#[path = "timeline_tracks.rs"]
mod timeline_tracks;

#[test]
fn sample_timeline_table_weight_blends_same_component_tracks() {
    // Two Transform3DPosition tracks drive the same node's position. At t=2 the
    // first samples y=2, the second y=4, both at weight 1. The runtime's
    // TimelineBlendCoordinator weight-averages them (y=3); the preview must
    // match that rather than last-write-wins (which would show y=4).
    let document = r#"
type = "acacia.timeline.timeline"
schema = "acacia.timeline"
duration = 4.0

[[tracks]]
id = "t-a"
name = "Lift A"
type = "Transform3DPosition"
binding = "Cube"

[[tracks.clips]]
id = "a0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 4.0, 0.0] }]

[[tracks]]
id = "t-b"
name = "Lift B"
type = "Transform3DPosition"
binding = "Cube"

[[tracks.clips]]
id = "b0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 8.0, 0.0] }]
"#;
    let table = toml::from_str::<acacia_binary::Table>(document).unwrap();
    match sample_timeline_table(&table, 2.0).as_slice() {
        [edit] => {
            assert_eq!(edit.node, "Cube");
            match &edit.value {
                TimelineSampleValue::Position(position) => assert!(
                    (position[1] - 3.0).abs() < 1e-5,
                    "two position tracks must weight-blend to y=3, got {}",
                    position[1]
                ),
                other => panic!("expected a position sample, got {other:?}"),
            }
        }
        other => panic!("expected one pooled position edit, got {}", other.len()),
    }
}

fn scene_node(name: &str, transform_3d: Option<acacia_node::TransformData3D>) -> NodeData {
    NodeData {
        id: Uuid::new_v4(),
        name: name.into(),
        order: 0,
        parent: None,
        dimension: Some(
            if transform_3d.is_some() {
                "3d"
            } else {
                "general"
            }
            .into(),
        ),
        transform_3d,
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

#[test]
fn apply_timeline_sample_patches_only_named_components() {
    let mut scene = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1),
            name: "Scene".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            scene_node(
                "Cube",
                Some(acacia_node::TransformData3D {
                    position: [0.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                }),
            ),
            scene_node("Floor", None),
        ],
    };
    let edits = vec![
        TimelineSampleEdit {
            node: "Cube".to_string(),
            value: TimelineSampleValue::Position([0.0, 2.0, 0.0]),
        },
        // No node named "Ghost": this edit must be dropped, not panic.
        TimelineSampleEdit {
            node: "Ghost".to_string(),
            value: TimelineSampleValue::Scale([9.0, 9.0, 9.0]),
        },
    ];
    apply_timeline_sample(&mut scene, &edits);

    let cube = &scene.nodes[0].transform_3d.as_ref().unwrap();
    assert_eq!(cube.position, [0.0, 2.0, 0.0], "position track applied");
    assert_eq!(cube.rotation, [0.0, 0.0, 0.0, 1.0], "rotation untouched");
    assert_eq!(cube.scale, [1.0, 1.0, 1.0], "scale untouched");
    // The general node never grows a 3D transform table.
    assert!(scene.nodes[1].transform_3d.is_none());
}

#[test]
fn apply_timeline_sample_skips_ambiguous_names() {
    let mut scene = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1),
            name: "Scene".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            scene_node(
                "Cube",
                Some(acacia_node::TransformData3D {
                    position: [0.0, 0.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                }),
            ),
            scene_node(
                "Cube",
                Some(acacia_node::TransformData3D {
                    position: [5.0, 5.0, 5.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                }),
            ),
        ],
    };
    let edits = vec![TimelineSampleEdit {
        node: "Cube".to_string(),
        value: TimelineSampleValue::Position([0.0, 2.0, 0.0]),
    }];
    apply_timeline_sample(&mut scene, &edits);
    // Neither duplicate-named node is moved -- an ambiguous binding is unsafe.
    assert_eq!(
        scene.nodes[0].transform_3d.as_ref().unwrap().position,
        [0.0, 0.0, 0.0]
    );
    assert_eq!(
        scene.nodes[1].transform_3d.as_ref().unwrap().position,
        [5.0, 5.0, 5.0]
    );
}

#[test]
fn timeline_add_track_and_clip_round_trip() {
    let (_temp, mut state, service, asset_id, source_file) = project_with_empty_timeline();

    let (op, track_id) = timeline_add_track(
        &service,
        &mut state,
        &asset_id,
        "Hero Move",
        "Transform3DPosition",
    )
    .unwrap();
    assert!(op.has_effect());
    let (tracks, _) = read_timeline_tracks(&source_file);
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].id, track_id);
    assert_eq!(tracks[0].name, "Hero Move");
    assert_eq!(tracks[0].type_name, "Transform3DPosition");
    assert!(!tracks[0].muted);
    assert!(!tracks[0].locked);

    let (_op, clip_id) =
        timeline_add_clip(&service, &mut state, &asset_id, &track_id, 2.0, 3.5).unwrap();
    let (tracks, clips) = read_timeline_tracks(&source_file);
    assert_eq!(tracks[0].clip_count, 1);
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].id, clip_id);
    assert_eq!(clips[0].track_id, track_id);
    assert_eq!(clips[0].start, 2.0);
    assert_eq!(clips[0].duration, 3.5);

    // The sibling inline collections written after `tracks` must stay at the
    // document root: converting `tracks = []` to a `[[tracks]]` section in
    // place would otherwise capture `markers`/`groups` into the last track.
    let text = std::fs::read_to_string(&source_file).unwrap();
    let table = toml::from_str::<acacia_binary::Table>(&text).unwrap();
    for key in ["bindings", "markers", "groups"] {
        assert!(
            table
                .get(key)
                .and_then(acacia_binary::Value::as_array)
                .is_some(),
            "root collection '{key}' must survive a track edit"
        );
    }
}

#[test]
fn timeline_add_clip_writes_what_a_non_transform_track_needs() {
    // The strict runtime loader rejects a whole asset over a clip missing a
    // key its type requires, so a new clip starts with them.
    let (_temp, mut state, service, asset_id, source_file) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&service, &mut state, &asset_id, "Trigger", "Activation").unwrap();

    timeline_add_clip(&service, &mut state, &asset_id, &track_id, 0.0, 1.0).unwrap();

    let text = std::fs::read_to_string(&source_file).unwrap();
    let table = toml::from_str::<acacia_binary::Table>(&text).unwrap();
    let track = table["tracks"].as_array().unwrap()[0].as_table().unwrap();
    let clip = track["clips"].as_array().unwrap()[0].as_table().unwrap();
    assert_eq!(clip["active_when_in_clip"].as_bool(), Some(true));
    assert!(clip.get("keyframes").is_none());
}

#[test]
fn timeline_move_and_trim_clip_update_timing() {
    let (_temp, mut state, service, asset_id, source_file) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&service, &mut state, &asset_id, "Cam", "Transform3DPosition").unwrap();
    let (_op, clip_id) =
        timeline_add_clip(&service, &mut state, &asset_id, &track_id, 1.0, 2.0).unwrap();

    timeline_move_clip(&service, &mut state, &asset_id, &track_id, &clip_id, 4.0).unwrap();
    let (_t, clips) = read_timeline_tracks(&source_file);
    assert_eq!(clips[0].start, 4.0);
    assert_eq!(clips[0].duration, 2.0, "move leaves duration intact");

    timeline_trim_clip(
        &service, &mut state, &asset_id, &track_id, &clip_id, 4.5, 0.75,
    )
    .unwrap();
    let (_t, clips) = read_timeline_tracks(&source_file);
    assert_eq!(clips[0].start, 4.5);
    assert_eq!(clips[0].duration, 0.75);
}

#[test]
fn timeline_remove_clip_and_track() {
    let (_temp, mut state, service, asset_id, source_file) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&service, &mut state, &asset_id, "A", "Transform3DPosition").unwrap();
    let (_op, clip_a) =
        timeline_add_clip(&service, &mut state, &asset_id, &track_id, 0.0, 1.0).unwrap();
    let (_op, clip_b) =
        timeline_add_clip(&service, &mut state, &asset_id, &track_id, 2.0, 1.0).unwrap();

    timeline_remove_clip(&service, &mut state, &asset_id, &track_id, &clip_a).unwrap();
    let (_t, clips) = read_timeline_tracks(&source_file);
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0].id, clip_b, "removing clip_a leaves clip_b");

    timeline_remove_track(&service, &mut state, &asset_id, &track_id).unwrap();
    let (tracks, clips) = read_timeline_tracks(&source_file);
    assert!(tracks.is_empty());
    assert!(
        clips.is_empty(),
        "removing the track drops its remaining clip"
    );
}

#[test]
fn timeline_add_and_remove_marker() {
    let (_temp, mut state, service, asset_id, source_file) = project_with_empty_timeline();
    let (_op, marker_id) =
        timeline_add_marker(&service, &mut state, &asset_id, "Signal", 3.0).unwrap();

    let text = std::fs::read_to_string(&source_file).unwrap();
    let table = toml::from_str::<acacia_binary::Table>(&text).unwrap();
    let markers = table
        .get("markers")
        .and_then(acacia_binary::Value::as_array)
        .unwrap();
    assert_eq!(markers.len(), 1);
    let marker = markers[0].as_table().unwrap();
    // The runtime `TimelineTomlLoader` rejects any marker key outside
    // id/type/time/binding/payload and requires `type`.
    let keys: Vec<&str> = marker.keys().map(String::as_str).collect();
    assert_eq!(keys, ["id", "time", "type"]);
    assert_eq!(
        marker.get("id").and_then(acacia_binary::Value::as_str),
        Some(marker_id.as_str())
    );
    assert_eq!(
        marker.get("type").and_then(acacia_binary::Value::as_str),
        Some("Signal")
    );
    assert_eq!(
        marker.get("time").and_then(acacia_binary::Value::as_float),
        Some(3.0)
    );

    timeline_remove_marker(&service, &mut state, &asset_id, &marker_id).unwrap();
    let text = std::fs::read_to_string(&source_file).unwrap();
    let table = toml::from_str::<acacia_binary::Table>(&text).unwrap();
    // Removing the last marker empties the array-of-tables, which serializes
    // to nothing; an absent key is equivalent to an empty marker list.
    let markers = table
        .get("markers")
        .and_then(acacia_binary::Value::as_array);
    assert!(
        markers.is_none_or(|markers| markers.is_empty()),
        "no markers remain"
    );
}

#[test]
fn timeline_add_marker_rejects_empty_type() {
    // The runtime loader requires a marker `type`; an empty one would make the
    // whole asset unloadable.
    let (_temp, mut state, service, asset_id, source_file) = project_with_empty_timeline();
    let before = std::fs::read(&source_file).unwrap();

    let result = timeline_add_marker(&service, &mut state, &asset_id, " ", 1.0);
    assert!(
        matches!(result, Err(EditorProjectError::InvalidTimelineEdit(_))),
        "an empty marker type must be rejected, got {result:?}"
    );
    assert_eq!(std::fs::read(&source_file).unwrap(), before);
}

#[test]
fn timeline_clip_edit_undo_and_redo_restore_bytes() {
    let (_temp, mut state, service, asset_id, source_file) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&service, &mut state, &asset_id, "A", "Transform3DPosition").unwrap();
    let (_op, clip_id) =
        timeline_add_clip(&service, &mut state, &asset_id, &track_id, 1.0, 2.0).unwrap();

    let before = std::fs::read(&source_file).unwrap();
    let op = timeline_move_clip(&service, &mut state, &asset_id, &track_id, &clip_id, 5.0).unwrap();
    let after = std::fs::read(&source_file).unwrap();
    assert_ne!(before, after);
    assert!(op.has_effect());

    op.undo(&service).unwrap();
    assert_eq!(
        std::fs::read(&source_file).unwrap(),
        before,
        "undo restores the pre-move bytes"
    );

    op.redo(&service).unwrap();
    assert_eq!(
        std::fs::read(&source_file).unwrap(),
        after,
        "redo reapplies the move"
    );
}

#[test]
fn timeline_add_track_preserves_existing_tracks_and_comments() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let relative_path = "assets/timelines/Hand.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"acacia.timeline.timeline\"\n\
         duration = 4.0\n\n\
         # keep this comment\n\
         [[tracks]]\n\
         id = \"t0\"\n\
         name = \"Existing\"\n\
         type = \"Transform3DPosition\"\n\
         muted = false\n\
         locked = false\n\n\
         [[tracks.clips]]\n\
         id = \"c0\"\n\
         start = 0.0\n\
         duration = 1.0\n",
    )
    .unwrap();
    let asset_id = import_project_asset(&service, &mut state, relative_path, false)
        .unwrap()
        .to_string();

    timeline_add_track(&service, &mut state, &asset_id, "Added", "Opacity").unwrap();

    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains("# keep this comment"), "comment preserved");
    assert!(text.contains("id = \"t0\""));
    assert!(text.contains("name = \"Existing\""));
    let (tracks, clips) = read_timeline_tracks(&source);
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].id, "t0");
    assert_eq!(tracks[1].name, "Added");
    assert_eq!(tracks[1].type_name, "Opacity");
    assert_eq!(
        clips.len(),
        1,
        "existing clip preserved, new track has none"
    );
}

#[test]
fn timeline_edits_reject_invalid_targets_and_values() {
    let (_temp, mut state, service, asset_id, _source) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&service, &mut state, &asset_id, "A", "Transform3DPosition").unwrap();

    let err =
        timeline_add_clip(&service, &mut state, &asset_id, "missing-track", 0.0, 1.0).unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::TimelineTrackNotFound { .. }
    ));

    let err = timeline_move_clip(
        &service,
        &mut state,
        &asset_id,
        &track_id,
        "missing-clip",
        1.0,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::TimelineClipNotFound { .. }
    ));

    let (_op, clip_id) =
        timeline_add_clip(&service, &mut state, &asset_id, &track_id, 0.0, 1.0).unwrap();
    let err =
        timeline_move_clip(&service, &mut state, &asset_id, &track_id, &clip_id, -1.0).unwrap_err();
    assert!(matches!(err, EditorProjectError::InvalidTimelineEdit(_)));

    let err = timeline_add_clip(&service, &mut state, &asset_id, &track_id, 0.0, 0.0).unwrap_err();
    assert!(matches!(err, EditorProjectError::InvalidTimelineEdit(_)));
}

#[test]
fn timeline_move_clip_to_same_start_is_no_op() {
    let (_temp, mut state, service, asset_id, _source) = project_with_empty_timeline();
    let (_op, track_id) =
        timeline_add_track(&service, &mut state, &asset_id, "A", "Transform3DPosition").unwrap();
    let (_op, clip_id) =
        timeline_add_clip(&service, &mut state, &asset_id, &track_id, 2.0, 1.0).unwrap();

    let op = timeline_move_clip(&service, &mut state, &asset_id, &track_id, &clip_id, 2.0).unwrap();
    assert!(
        !op.has_effect(),
        "moving a clip to its current start changes nothing"
    );
}
