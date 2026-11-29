use super::*;
use acacia_ui_controls::TimeSpanDrag;

#[test]
fn timeline_gestures_keep_untouched_timing_at_source_precision() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("timeline-precision");
    let (mut session, _) = EditorSession::create_project(&project, None).unwrap();
    let (created, path) = session.create_timeline("Shot", 8.0);
    assert!(created.is_success());
    let path = path.unwrap();
    let id = session
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id;
    session.select_asset(&id);
    assert!(session.timeline_add_default_track().is_success());
    assert!(session.timeline_append_clip().is_success());
    let view = session.snapshot().timeline_panel.unwrap();
    let track = &view.tracks[0].id;
    let clip = &view.clips[0].id;
    let start = 1.5888825642598103;
    let duration = 1.5157939759480836;
    assert!(
        session
            .timeline_trim_clip(&id, track, clip, start, duration)
            .is_success()
    );
    let source = project.join(path);
    let before = std::fs::read(&source).unwrap();
    for (mode, expected) in [
        (TimeSpanDrag::Move, [start + 0.5, duration]),
        (TimeSpanDrag::TrimEnd, [start, duration + 0.5]),
        (TimeSpanDrag::TrimStart, [start + 0.5, duration - 0.5]),
    ] {
        session.begin_timeline_drag(track, clip, mode, 100.0, 100.0);
        session.update_timeline_drag(150.0);
        assert!(session.commit_timeline_drag().is_success());
        let document = std::fs::read_to_string(&source)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        let clip = &document["tracks"][0]["clips"][0];
        assert_eq!(clip["start"].as_float().unwrap(), expected[0]);
        let actual_duration = clip["duration"].as_float().unwrap();
        if mode == TimeSpanDrag::TrimStart {
            assert!((actual_duration - expected[1]).abs() <= f64::EPSILON * 4.0);
            assert_eq!(expected[0] + actual_duration, start + duration);
        } else {
            assert_eq!(actual_duration, expected[1]);
        }
        assert!(session.undo().is_success());
        assert_eq!(std::fs::read(&source).unwrap(), before);
    }
}

#[test]
fn timeline_gestures_preview_without_writes_and_commit_one_undoable_edit() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("timeline-editor");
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
    session.select_asset(&id);
    let added = session.timeline_add_default_track();
    assert!(added.is_success(), "{added:?}");
    assert!(session.timeline_append_clip().is_success());
    assert!(session.timeline_append_clip().is_success());
    let view = session.snapshot().timeline_panel.unwrap();
    assert_eq!(view.tracks[0].name, "Track 1");
    assert_eq!(
        view.clips.iter().map(|clip| clip.start).collect::<Vec<_>>(),
        vec![0.0, 1.0]
    );
    let track = &view.tracks[0].id;
    let clip = &view.clips[0].id;
    let source = project.join(path);
    let before = std::fs::read(&source).unwrap();
    session.begin_timeline_drag(track, clip, TimeSpanDrag::Move, 100.0, 100.0);
    let preview = session.update_timeline_drag(300.0);
    assert_eq!(preview.drag.unwrap().range.start, 2.0);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert!(session.commit_timeline_drag().is_success());
    let edited = std::fs::read(&source).unwrap();
    assert_ne!(edited, before);
    assert_eq!(
        session.snapshot().timeline_panel.unwrap().clips[0].start,
        2.0
    );
    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert!(session.redo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), edited);

    session.begin_timeline_drag(track, clip, TimeSpanDrag::TrimEnd, 100.0, 100.0);
    session.update_timeline_drag(400.0);
    session.cancel_timeline_drag();
    assert_eq!(
        session.commit_timeline_drag().status,
        EditorCommandStatus::NoOp
    );
    assert_eq!(std::fs::read(&source).unwrap(), edited);
    session.begin_timeline_drag(track, clip, TimeSpanDrag::Move, 100.0, 100.0);
    session.update_timeline_drag(400.0);
    session.select_project_settings();
    assert_eq!(
        session.commit_timeline_drag().status,
        EditorCommandStatus::NoOp
    );
    assert_eq!(std::fs::read(&source).unwrap(), edited);

    session.select_asset(&id);
    session.select_timeline_clip(track, clip);
    assert!(session.timeline_remove_selected_clip().is_success());
    assert_eq!(session.snapshot().timeline_panel.unwrap().clips.len(), 1);
    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), edited);
}
