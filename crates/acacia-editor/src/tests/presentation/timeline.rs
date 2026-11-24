use super::*;
use crate::state::{EditorState, TimelineTrackView};

fn snapshot() -> EditorPanelSnapshot {
    let mut snapshot = EditorState::default().snapshot();
    snapshot.project_path = "/tmp/timeline-project".into();
    snapshot.timeline_panel = Some(TimelinePanelView {
        asset_id: "timeline".into(),
        asset_name: "Sequence".into(),
        is_tween: false,
        revision: String::new(),
        context_label: "Asset".into(),
        status_label: String::new(),
        editable: true,
        playback_enabled: true,
        track_types: Vec::new(),
        duration: 10.0,
        tracks: vec![TimelineTrackView {
            id: "track".into(),
            name: "Track".into(),
            type_name: "TransformPosition".into(),
            binding: String::new(),
            binding_label: "Unbound".into(),
            muted: false,
            locked: false,
            clip_count: 1,
            fields: Vec::new(),
        }],
        clips: vec![TimelineClipView {
            id: "clip".into(),
            track_id: "track".into(),
            start: 1.0,
            duration: 2.0,
            speed: 1.0,
            curve: false,
            discrete: false,
            keys: Vec::new(),
            fields: Vec::new(),
            payload: Vec::new(),
        }],
        markers: Vec::new(),
    });
    snapshot
}

#[test]
fn pointer_capture_keeps_original_time_mapping_and_commits_once() {
    let snapshot = snapshot();
    let view = TimelineView::default();
    let initial = view.begin_drag(&snapshot, "track", "clip", TimeSpanDrag::Move, 100.0, 100.0);
    assert_eq!(initial.clip, "clip");
    assert!(initial.drag.is_none());
    let first = view.update_drag(&snapshot, 200.0).drag.unwrap();
    assert_eq!(
        first.range,
        TimeSpan {
            start: 2.0,
            duration: 2.0
        }
    );
    let second = view.update_drag(&snapshot, 250.0).drag.unwrap();
    assert_eq!(
        second.range,
        TimeSpan {
            start: 2.5,
            duration: 2.0
        }
    );
    let commit = view.finish_drag(&snapshot).unwrap();
    assert_eq!(commit.asset, "timeline");
    assert_eq!(commit.track, "track");
    assert_eq!(commit.clip, "clip");
    assert_eq!(commit.mode, TimeSpanDrag::Move);
    assert_eq!(commit.range, second.range);
    assert!(view.finish_drag(&snapshot).is_none());
    assert!(view.project(&snapshot).drag.is_none());
}

#[test]
fn clicks_and_cancelled_drags_never_produce_an_authoring_commit() {
    let snapshot = snapshot();
    let view = TimelineView::default();
    view.begin_drag(&snapshot, "track", "clip", TimeSpanDrag::Move, 100.0, 100.0);
    assert!(view.update_drag(&snapshot, 102.0).drag.is_none());
    assert!(view.finish_drag(&snapshot).is_none());
    view.begin_drag(
        &snapshot,
        "track",
        "clip",
        TimeSpanDrag::TrimStart,
        100.0,
        100.0,
    );
    let trimmed = view.update_drag(&snapshot, 150.0).drag.unwrap();
    assert_eq!(
        trimmed.range,
        TimeSpan {
            start: 1.5,
            duration: 1.5
        }
    );
    view.cancel_drag(&snapshot);
    assert!(view.finish_drag(&snapshot).is_none());
}

#[test]
fn document_changes_edits_and_track_locks_invalidate_pending_drags() {
    for changed in 0..3 {
        let mut snapshot = snapshot();
        let view = TimelineView::default();
        view.begin_drag(
            &snapshot,
            "track",
            "clip",
            TimeSpanDrag::TrimEnd,
            100.0,
            100.0,
        );
        view.update_drag(&snapshot, 200.0);
        match changed {
            0 => snapshot.timeline_panel.as_mut().unwrap().asset_id = "another-timeline".into(),
            1 => snapshot.timeline_panel.as_mut().unwrap().clips[0].start = 4.0,
            _ => snapshot.timeline_panel.as_mut().unwrap().tracks[0].locked = true,
        }
        assert!(view.finish_drag(&snapshot).is_none());
        assert!(view.project(&snapshot).drag.is_none());
    }
}

#[test]
fn selection_capabilities_and_playhead_follow_the_current_context() {
    let mut snapshot = snapshot();
    let view = TimelineView::default();
    assert!(view.project(&snapshot).can_add_clip);
    assert!(!view.project(&snapshot).can_remove_clip);
    assert!(view.select(&snapshot, "track", "clip").can_remove_clip);
    assert_eq!(view.scrub(&snapshot, 20.0).playhead, 10.0);
    snapshot.timeline_panel.as_mut().unwrap().tracks[0].locked = true;
    let selected = view.project(&snapshot);
    assert!(!selected.can_add_clip && !selected.can_remove_clip);
    view.begin_drag(&snapshot, "track", "clip", TimeSpanDrag::Move, 0.0, 100.0);
    assert!(view.update_drag(&snapshot, 200.0).drag.is_none());
    snapshot.project_path = "/tmp/another-timeline-project".into();
    assert_eq!(view.project(&snapshot).playhead, 0.0);
    snapshot.timeline_panel = None;
    assert_eq!(view.project(&snapshot), TimelineSelection::default());
}
