//! A track the timeline does not know by name, authored through a registered
//! descriptor and the same document, gestures and history as a transform track.

use super::*;
use crate::project::timeline::{
    TimelineClipContext, TimelineTrackDescriptor, register_timeline_track,
    timeline_edit_clip_payload,
};
use crate::session::EditorSession;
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

    fn new_clip(&self, context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, String> {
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
    ) -> Result<(), String> {
        match field {
            "cue" => clip["cue"] = toml_edit::value(value),
            "start" => clip["start"] = toml_edit::value(99.0),
            _ => return Err(format!("no field '{field}'")),
        }
        Ok(())
    }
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
        timeline_add_track(&service, &mut state, &asset_id, "Move", "TransformPosition").unwrap();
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
        fn new_clip(&self, _: &TimelineClipContext<'_>) -> Result<toml_edit::Table, String> {
            let mut payload = toml_edit::Table::new();
            for key in self.1 {
                payload[key] = toml_edit::value(1.0);
            }
            Ok(payload)
        }
        fn edit_clip(&self, _: &mut toml_edit::Table, _: &str, _: &str) -> Result<(), String> {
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
        "TransformPosition",
        "TransformScale",
        "TransformRotation",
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

    // Scrubbing over it moves the playhead and drives no transform.
    assert_eq!(session.scrub_timeline(start as f32).playhead, start as f32);
    assert!(session.sample_selected_timeline(start as f32).is_empty());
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
    let (mut reopened, _) = EditorSession::open_project(&project).unwrap();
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
