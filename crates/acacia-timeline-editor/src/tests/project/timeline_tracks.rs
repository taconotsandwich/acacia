//! A track the timeline does not know by name, authored through a registered
//! descriptor and the same document, gestures and history as a transform track.

use super::*;
use crate::project::{
    BUILTIN_TRACK_TYPES, TimelineClipContext, TimelineTrackDescriptor, register_timeline_track,
    timeline_edit_clip_payload, timeline_inspector_fields, timeline_track_types,
};
use crate::session::{TimelineEditing, TimelineGestures, TimelineKeys, TimelineScrub};
use acacia_editor::session::EditorSession;
use acacia_editor::state::InspectorField;
use acacia_ui_controls::TimeSpanDrag;
use std::path::Path;
use std::sync::Arc;

/// A test track whose clips carry a `cue`. Each test names its own type: the
/// registry outlives a test and holds one descriptor per type.
struct CueTrack(&'static str);

impl TimelineTrackDescriptor for CueTrack {
    fn type_name(&self) -> &str {
        self.0
    }

    fn new_clip(&self, context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, TimelineTrackError> {
        let mut payload = toml_edit::Table::new();
        payload["cue"] = toml_edit::value(context.binding.unwrap_or("unbound"));
        payload["length"] = toml_edit::value(context.duration);
        Ok(payload)
    }

    fn edit_clip(
        &self,
        clip: &mut toml_edit::Table,
        field: &str,
        value: &str,
    ) -> Result<(), TimelineTrackError> {
        match field {
            "cue" => clip["cue"] = toml_edit::value(value),
            "start" => clip["start"] = toml_edit::value(99.0),
            _ => return Err(TimelineTrackError::UnknownField { field: field.to_owned() }),
        }
        Ok(())
    }
}

/// A test track that shows its clips' `cue` and reports it under the playhead.
struct PreviewTrack(&'static str);

impl TimelineTrackDescriptor for PreviewTrack {
    fn type_name(&self) -> &str {
        self.0
    }

    fn new_clip(&self, _context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, TimelineTrackError> {
        let mut payload = toml_edit::Table::new();
        payload["cue"] = toml_edit::value("hit");
        Ok(payload)
    }

    fn edit_clip(
        &self,
        clip: &mut toml_edit::Table,
        field: &str,
        value: &str,
    ) -> Result<(), TimelineTrackError> {
        if field != "cue" {
            return Err(TimelineTrackError::UnknownField { field: field.to_owned() });
        }
        clip["cue"] = toml_edit::value(value);
        Ok(())
    }

    fn clip_fields(&self, clip: &acacia_binary::Table) -> Vec<InspectorField> {
        let cue = clip
            .get("cue")
            .and_then(acacia_binary::Value::as_str)
            .unwrap_or_default();
        let mut row = InspectorField::new("", "Cue", cue);
        row.editable = true;
        row.field_key = "cue".to_string();
        row.editor_kind = "text".to_string();
        vec![row]
    }

    fn sample_clip(&self, clip: &acacia_binary::Table, _local_time: f32) -> Option<String> {
        clip.get("cue")
            .and_then(acacia_binary::Value::as_str)
            .map(str::to_string)
    }
}

/// A session on a new project with a timeline selected, and that timeline's id,
/// project directory and registry path.
fn session_with_timeline() -> (tempfile::TempDir, EditorSession, String, PathBuf, String) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("timeline-tracks");
    let (mut session, _) = EditorSession::create_project(&project, None).unwrap();
    let (created, path) = session.create_timeline("Shot", 8.0);
    assert!(created.is_success(), "{created:?}");
    let path = path.unwrap();
    let id = session
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id;
    assert!(session.select_asset(&id).is_success());
    (temp, session, id, project, path)
}

fn document(source: &Path) -> toml_edit::DocumentMut {
    std::fs::read_to_string(source)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap()
}

#[test]
fn a_registered_track_creates_edits_moves_and_trims_clips() {
    register_timeline_track(Arc::new(CueTrack("TestCueAuthoring"))).unwrap();
    let (_temp, mut state, service, asset_id, source) = project_with_empty_timeline();
    let (_op, track) =
        timeline_add_track(&service, &mut state, &asset_id, "Cues", "TestCueAuthoring").unwrap();
    let (_op, clip) = timeline_add_clip(&service, &mut state, &asset_id, &track, 1.0, 2.0).unwrap();

    let written = document(&source);
    let written = &written["tracks"][0]["clips"][0];
    assert_eq!(written["id"].as_str(), Some(clip.as_str()));
    assert_eq!(written["start"].as_float(), Some(1.0));
    assert_eq!(written["duration"].as_float(), Some(2.0));
    assert_eq!(written["length"].as_float(), Some(2.0));
    assert!(
        written["cue"].as_str().is_some(),
        "the descriptor's payload"
    );
    let (_, clips) = read_timeline_tracks(&source);
    assert_eq!(clips.len(), 1, "the panel shows the clip like any other");
    assert_eq!(clips[0].track_id, track);

    let before = std::fs::read(&source).unwrap();
    let edit = timeline_edit_clip_payload(
        &service, &mut state, &asset_id, &track, &clip, "cue", "drop",
    )
    .unwrap();
    assert!(edit.has_effect());
    let after = std::fs::read(&source).unwrap();
    assert_eq!(
        document(&source)["tracks"][0]["clips"][0]["cue"].as_str(),
        Some("drop")
    );
    edit.undo(&service).unwrap();
    assert_eq!(
        std::fs::read(&source).unwrap(),
        before,
        "one edit, one undo"
    );
    edit.redo(&service).unwrap();
    assert_eq!(std::fs::read(&source).unwrap(), after);

    timeline_move_clip(&service, &mut state, &asset_id, &track, &clip, 3.0).unwrap();
    timeline_trim_clip(&service, &mut state, &asset_id, &track, &clip, 3.5, 1.5).unwrap();
    let moved = document(&source);
    let moved = &moved["tracks"][0]["clips"][0];
    assert_eq!(moved["start"].as_float(), Some(3.5));
    assert_eq!(moved["duration"].as_float(), Some(1.5));
    assert_eq!(
        moved["cue"].as_str(),
        Some("drop"),
        "timing leaves the payload"
    );
}

#[test]
fn a_refused_payload_edit_leaves_the_document_alone() {
    register_timeline_track(Arc::new(CueTrack("TestCueRefusal"))).unwrap();
    let (_temp, mut state, service, asset_id, source) = project_with_empty_timeline();
    let (_op, cues) =
        timeline_add_track(&service, &mut state, &asset_id, "Cues", "TestCueRefusal").unwrap();
    let (_op, clip) = timeline_add_clip(&service, &mut state, &asset_id, &cues, 1.0, 2.0).unwrap();
    let (_op, moves) =
        timeline_add_track(&service, &mut state, &asset_id, "Move", "Transform3DPosition").unwrap();
    let (_op, moved) =
        timeline_add_clip(&service, &mut state, &asset_id, &moves, 1.0, 2.0).unwrap();
    let before = std::fs::read(&source).unwrap();

    for (track, clip, field, why) in [
        (&cues, &clip, "missing", "the descriptor refused"),
        (&cues, &clip, "start", "the descriptor reached the timing"),
        (&moves, &moved, "cue", "a transform track has no descriptor"),
    ] {
        let edit =
            timeline_edit_clip_payload(&service, &mut state, &asset_id, track, clip, field, "drop");
        assert!(
            matches!(edit, Err(EditorProjectError::InvalidTimelineEdit(_))),
            "{why}: {edit:?}"
        );
        assert_eq!(std::fs::read(&source).unwrap(), before, "{why}");
    }
    assert!(matches!(
        timeline_edit_clip_payload(&service, &mut state, &asset_id, &cues, "gone", "cue", "x"),
        Err(EditorProjectError::TimelineClipNotFound { .. })
    ));
}

#[test]
fn a_descriptor_cannot_write_what_the_timeline_owns() {
    struct Payload(&'static str, &'static [&'static str]);
    impl TimelineTrackDescriptor for Payload {
        fn type_name(&self) -> &str {
            self.0
        }
        fn new_clip(&self, _: &TimelineClipContext<'_>) -> Result<toml_edit::Table, TimelineTrackError> {
            let mut payload = toml_edit::Table::new();
            for key in self.1 {
                payload[key] = toml_edit::value(1.0);
            }
            Ok(payload)
        }
        fn edit_clip(&self, _: &mut toml_edit::Table, _: &str, _: &str) -> Result<(), TimelineTrackError> {
            Ok(())
        }
    }

    register_timeline_track(Arc::new(Payload("TestEmpty", &[]))).unwrap();
    register_timeline_track(Arc::new(Payload("TestTimed", &["start"]))).unwrap();
    let (_temp, mut state, service, asset_id, source) = project_with_empty_timeline();
    for type_name in ["TestEmpty", "TestTimed"] {
        let (_op, track) =
            timeline_add_track(&service, &mut state, &asset_id, "T", type_name).unwrap();
        let before = std::fs::read(&source).unwrap();
        let added = timeline_add_clip(&service, &mut state, &asset_id, &track, 0.0, 1.0);
        assert!(
            matches!(added, Err(EditorProjectError::InvalidTimelineEdit(_))),
            "{type_name}: {added:?}"
        );
        assert_eq!(std::fs::read(&source).unwrap(), before);
    }

    for taken in [
        "Transform3DPosition",
        "Transform3DScale",
        "Transform3DRotation",
        "TestEmpty",
    ] {
        assert!(
            register_timeline_track(Arc::new(CueTrack(taken))).is_err(),
            "{taken} is already spoken for"
        );
    }
}

#[test]
fn a_registered_track_uses_the_timeline_gestures_and_reopens() {
    crate::initialize_editor_registry();
    register_timeline_track(Arc::new(CueTrack("TestCueGestures"))).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("timeline-tracks");
    let (mut session, _) = EditorSession::create_project(&project, None).unwrap();
    let (created, path) = session.create_timeline("Shot", 8.0);
    assert!(created.is_success(), "{created:?}");
    let path = path.unwrap();
    let asset = |session: &EditorSession| {
        session
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
    };
    let id = asset(&session);
    session.select_asset(&id);
    let added = session.timeline_add_track(&id, "Cues", "TestCueGestures");
    assert!(added.is_success(), "{added:?}");
    let track = session.snapshot().timeline_panel.unwrap().tracks[0]
        .id
        .clone();
    session.select_timeline_clip(&track, "");
    let appended = session.timeline_append_clip();
    assert!(appended.is_success(), "{appended:?}");
    let view = session.snapshot().timeline_panel.unwrap();
    let clip = view.clips[0].id.clone();
    let (start, duration) = (view.clips[0].start, view.clips[0].duration);
    let source = project.join(&path);
    let before = std::fs::read(&source).unwrap();

    // A drag previews without a write, and cancelling it forgets the preview.
    session.begin_timeline_drag(&track, &clip, TimeSpanDrag::Move, 100.0, 100.0);
    let preview = session.update_timeline_drag(150.0);
    assert!(preview.drag.is_some(), "the drag previews on the lane");
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert!(session.cancel_timeline_drag().drag.is_none());
    assert_eq!(
        std::fs::read(&source).unwrap(),
        before,
        "cancel writes nothing"
    );
    let cancelled = session.snapshot().timeline_panel.unwrap();
    assert_eq!(cancelled.clips[0].start, start);
    assert_eq!(cancelled.clips[0].duration, duration);
    assert!(
        !session.commit_timeline_drag().is_success(),
        "nothing left to commit"
    );

    // A track that declares no sampling previews nothing: the playhead moves over
    // its clip and no value comes back.
    let inside = start as f32 + 0.5;
    assert_eq!(session.scrub_timeline(inside).playhead, inside);
    assert!(session.sample_selected_timeline(inside).is_empty());
    assert_eq!(
        std::fs::read(&source).unwrap(),
        before,
        "scrub writes nothing"
    );

    // The transform tracks' gestures commit it, one undo entry each.
    session.begin_timeline_drag(&track, &clip, TimeSpanDrag::Move, 100.0, 100.0);
    session.update_timeline_drag(150.0);
    assert!(session.commit_timeline_drag().is_success());
    let moved = std::fs::read(&source).unwrap();
    assert_ne!(moved, before);
    session.begin_timeline_drag(&track, &clip, TimeSpanDrag::TrimEnd, 100.0, 100.0);
    session.update_timeline_drag(150.0);
    assert!(session.commit_timeline_drag().is_success());
    let trimmed = std::fs::read(&source).unwrap();
    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), moved);
    assert!(session.redo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), trimmed);
    let marked = session.timeline_add_marker(&id, "Beat", start + 1.0);
    assert!(marked.is_success(), "{marked:?}");
    let marked = std::fs::read(&source).unwrap();
    drop(session);

    // Reopening reads back what the gestures wrote, payload included.
    let (mut reopened, _) = EditorSession::open_project(&project, None).unwrap();
    let id = asset(&reopened);
    reopened.select_asset(&id);
    let view = reopened.snapshot().timeline_panel.unwrap();
    assert_eq!(view.tracks[0].id, track);
    assert_eq!(view.clips[0].id, clip);
    assert_eq!(view.clips[0].start, start + 0.5);
    assert_eq!(view.clips[0].duration, duration + 0.5);
    let written = document(&source);
    let written = &written["tracks"][0]["clips"][0];
    assert_eq!(
        written["length"].as_float(),
        Some(duration),
        "the payload stayed"
    );
    assert_eq!(std::fs::read(&source).unwrap(), marked);
}

#[test]
fn a_registered_track_samples_through_its_descriptor() {
    register_timeline_track(Arc::new(PreviewTrack("TestCueSampled"))).unwrap();
    register_timeline_track(Arc::new(CueTrack("TestCueSilent"))).unwrap();
    let document = r#"
type = "TimelineAsset"
duration = 8.0

[[tracks]]
id = "lift"
type = "Transform3DPosition"
binding = "Cube"

[[tracks.clips]]
id = "l0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 4.0, value = [0.0, 4.0, 0.0] }]

[[tracks]]
id = "cues"
type = "TestCueSampled"

[[tracks.clips]]
id = "before"
start = 0.0
duration = 1.0
cue = "a"

[[tracks.clips]]
id = "under"
start = 1.5
duration = 2.0
speed = 2.0
cue = "b"

[[tracks]]
id = "muted"
type = "TestCueSampled"
muted = true

[[tracks.clips]]
id = "m0"
start = 0.0
duration = 8.0
cue = "c"

[[tracks]]
id = "silent"
type = "TestCueSilent"

[[tracks.clips]]
id = "s0"
start = 0.0
duration = 8.0
cue = "d"

[[tracks]]
id = "unloaded"
type = "TestCueNotRegistered"
binding = "Cube"

[[tracks.clips]]
id = "u0"
start = 0.0
duration = 8.0
cue = "e"
"#;
    let table = toml::from_str::<acacia_binary::Table>(document).unwrap();
    let edits = sample_timeline_table(&table, 2.0);
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert!(matches!(edits[0].value, TimelineSampleValue::Position(_)));
    assert_eq!(edits[1].node, "", "the track has no binding");
    assert_eq!(
        edits[1].value,
        TimelineSampleValue::Track {
            type_name: "TestCueSampled".to_string(),
            track: "cues".to_string(),
            clip: "under".to_string(),
            local_time: 1.0,
            value: "b".to_string(),
        }
    );
    assert!(
        sample_timeline_table(&table, 3.5)
            .iter()
            .all(|edit| matches!(edit.value, TimelineSampleValue::Position(_))),
        "a clip's end is past its span"
    );
}

#[test]
fn a_sampled_track_moves_no_transform() {
    let transform = acacia_node::TransformData3D {
        position: [1.0, 2.0, 3.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
    };
    let mut scene = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x1),
            name: "Scene".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![scene_node("Cube", Some(transform.clone()))],
    };
    apply_timeline_sample(
        &mut scene,
        &[TimelineSampleEdit {
            node: "Cube".to_string(),
            value: TimelineSampleValue::Track {
                type_name: "TestCue".to_string(),
                track: "cues".to_string(),
                clip: "c0".to_string(),
                local_time: 0.5,
                value: "hit".to_string(),
            },
        }],
    );
    assert_eq!(scene.nodes[0].transform_3d.as_ref(), Some(&transform));
}

#[test]
fn a_registered_clip_shows_its_payload_and_edits_with_history() {
    register_timeline_track(Arc::new(PreviewTrack("TestCueInspected"))).unwrap();
    let (_temp, mut session, id, project, path) = session_with_timeline();
    let source = project.join(&path);
    assert!(
        session
            .timeline_add_track_of_type("TestCueInspected")
            .is_success()
    );
    assert!(session.timeline_append_clip().is_success());
    let view = session.snapshot().timeline_panel.unwrap();
    let (track, clip) = (view.tracks[0].id.clone(), view.clips[0].id.clone());
    let row = view.clips[0].payload[0].clone();
    assert_eq!(row.group, format!("Clip {clip}"));
    assert_eq!(row.name, "Cue");
    assert_eq!(row.value, "hit");
    assert!(row.editable);
    assert_eq!(row.field_key, format!("tracks[{track}].clips[{clip}].cue"));
    assert!(timeline_inspector_fields(&project, &path).contains(&row));

    // The row's key takes an edit through the inspector's route to `edit_clip`.
    let added = std::fs::read(&source).unwrap();
    let inspected = session.set_asset_field(&id, &row.field_key, "boom");
    assert!(inspected.is_success(), "{inspected:?}");
    let payload = |session: &EditorSession| {
        session.snapshot().timeline_panel.unwrap().clips[0].payload[0]
            .value
            .clone()
    };
    assert_eq!(payload(&session), "boom");
    let inspected = std::fs::read(&source).unwrap();
    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), added);
    assert!(session.redo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), inspected);

    // The session's own method journals the same way.
    let edited = session.timeline_edit_clip_payload(&id, &track, &clip, "cue", "crash");
    assert!(edited.is_success(), "{edited:?}");
    assert_eq!(payload(&session), "crash");
    let edited = std::fs::read(&source).unwrap();
    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), inspected);
    assert!(session.redo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), edited);

    // A field the descriptor refuses, and a key that names no field, write nothing.
    let refused = session.timeline_edit_clip_payload(&id, &track, &clip, "volume", "1");
    assert!(!refused.is_success(), "{refused:?}");
    assert!(!session.set_asset_field(&id, "tracks[x]", "1").is_success());
    assert_eq!(std::fs::read(&source).unwrap(), edited);
    assert!(session.set_asset_field(&id, "duration", "9").is_success());
    assert_eq!(session.snapshot().timeline_panel.unwrap().duration, 9.0);
}

#[test]
fn a_locked_track_shows_its_payload_read_only() {
    register_timeline_track(Arc::new(PreviewTrack("TestCueLocked"))).unwrap();
    let document = r#"
[[tracks]]
id = "cues"
type = "TestCueLocked"
locked = true

[[tracks.clips]]
id = "c0"
start = 0.0
duration = 1.0
cue = "hit"
"#;
    let table = toml::from_str::<acacia_binary::Table>(document).unwrap();
    let (_, clips) = parse_timeline_tracks(&table);
    assert_eq!(clips[0].payload[0].value, "hit");
    assert!(!clips[0].payload[0].editable);
}

#[test]
fn a_track_type_comes_from_the_built_in_tracks_then_the_registered() {
    register_timeline_track(Arc::new(CueTrack("TestCueListed"))).unwrap();
    let types = timeline_track_types();
    assert_eq!(types[..BUILTIN_TRACK_TYPES.len()], *BUILTIN_TRACK_TYPES);
    assert!(
        types[BUILTIN_TRACK_TYPES.len()..]
            .iter()
            .any(|ty| ty == "TestCueListed")
    );
    let (_temp, session, _, _, _) = session_with_timeline();
    let view = session.snapshot().timeline_panel.unwrap();
    assert!(view.track_types.iter().any(|ty| ty == "TestCueListed"));
    assert_eq!(view.track_types[0], BUILTIN_TRACK_TYPES[0]);
}

#[test]
fn adding_a_registered_track_selects_it() {
    register_timeline_track(Arc::new(CueTrack("TestCueSelected"))).unwrap();
    let (_temp, mut session, ..) = session_with_timeline();
    let selected = |session: &EditorSession| session.snapshot().timeline_selection.track;
    let track_at = |session: &EditorSession, index: usize| {
        session.snapshot().timeline_panel.unwrap().tracks[index]
            .id
            .clone()
    };

    // A transform add keeps the track the panel already has.
    for _ in 0..2 {
        assert!(session.timeline_add_default_track().is_success());
    }
    let view = session.snapshot().timeline_panel.unwrap();
    assert_eq!(view.tracks[1].type_name, "Transform3DPosition");
    let first = track_at(&session, 0);
    assert_eq!(selected(&session), first);

    // A registered track is the selection after its add.
    assert!(
        session
            .timeline_add_track_of_type("TestCueSelected")
            .is_success()
    );
    let registered = track_at(&session, 2);
    assert_eq!(selected(&session), registered);
    assert!(session.timeline_append_clip().is_success());
    let view = session.snapshot().timeline_panel.unwrap();
    assert_eq!(view.clips[0].track_id, registered);

    // A further transform add leaves it selected; a further registered add moves on.
    assert!(session.timeline_add_default_track().is_success());
    assert_eq!(selected(&session), registered);
    assert!(
        session
            .timeline_add_track_of_type("TestCueSelected")
            .is_success()
    );
    assert_eq!(selected(&session), track_at(&session, 4));
}

#[test]
fn retired_ui_property_tracks_are_reserved_non_editable_and_keep_source() {
    assert!(!BUILTIN_TRACK_TYPES.contains(&"UiProperty"));
    assert!(register_timeline_track(Arc::new(CueTrack("UiProperty"))).is_err());

    let (_temp, mut session, id, project, path) = session_with_timeline();
    let source = project.join(&path);
    assert!(!session.timeline_add_track_of_type("UiProperty").is_success());

    let retired_source = r##"type = "TimelineAsset"
schema = "acacia.timeline"
duration = 4.0

[[bindings]]
id = "Root"
kind = "Entity"
required = true

[[tracks]]
id = "track-16"
name = "Opacity"
type = "UiProperty"
binding = "Root"
element = "#panel"
property = "opacity"

[[tracks.clips]]
id = "clip-16"
start = 0.0
duration = 1.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = 0.0 }, { time = 1.0, value = 1.0 }]
"##;
    std::fs::write(&source, retired_source).unwrap();

    let view = session.snapshot().timeline_panel.unwrap();
    assert!(!view.editable);
    assert!(!view.playback_enabled);
    assert!(view.tracks.is_empty());
    assert!(
        view.status_label
            .contains("track 'track-16', clip 'clip-16' (tracks[0].clips[0]): UiProperty clips were removed."),
        "{}",
        view.status_label
    );

    let edit = session.set_asset_field(&id, "duration", "6");
    assert!(!edit.is_success(), "{edit:?}");
    assert_eq!(std::fs::read_to_string(&source).unwrap(), retired_source);
}
