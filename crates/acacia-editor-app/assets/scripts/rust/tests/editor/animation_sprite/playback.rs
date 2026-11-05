//! Playing, pausing and scrubbing the preview, and what it shows.

use super::*;

#[test]
fn the_preview_plays_pauses_and_restarts_on_the_runtime_animator() {
    let mut project = fixture();
    let before = project.source();

    assert!(project.shown("animation-preview-play"));
    assert!(!project.shown("animation-preview-pause"));
    assert!(
        project
            .text("animation-preview-frame")
            .starts_with("Frame 0 · ")
    );
    assert_eq!(project.text("animation-sprite-time"), "0.000s");
    assert_eq!(project.text("animation-preview-total"), "0.6s per cycle");

    project.press("animation-preview-play");
    assert!(project.preview().playing);
    assert!(!project.shown("animation-preview-play"));
    assert!(project.shown("animation-preview-pause"));

    // Frames last 0.1, 0.2 and 0.3 seconds, and the clip repeats forever.
    for (step, frame, label) in [
        (0.15, 1, "Frame 1 · "),
        (0.2, 2, "Frame 2 · "),
        (0.3, 0, "Frame 0 · "),
    ] {
        project.elapse(step);
        assert_eq!(project.preview().frame, Some(frame));
        project.elapse(0.0);
        assert!(
            project.text("animation-preview-frame").starts_with(label),
            "{}",
            project.text("animation-preview-frame")
        );
    }
    // The panel's playhead follows the frame the animator is on.
    project.elapse(0.15);
    assert_eq!(project.preview().frame, Some(1));
    assert!(close(project.playhead(), 0.1), "{}", project.playhead());

    project.press("animation-preview-pause");
    run_until_idle(&mut project.app);
    assert!(!project.preview().playing);
    assert!(project.shown("animation-preview-play"));
    let paused = project.preview().time;
    wait(&mut project.app, 1.0);
    assert_eq!(project.preview().time, paused);

    // Playing on picks up where it paused: on that frame, and then on the next.
    assert_eq!(project.preview().frame, Some(1));
    project.press("animation-preview-play");
    assert_eq!(project.preview().frame, Some(1));
    project.elapse(0.1);
    assert_eq!(project.preview().frame, Some(2));
    let resumed = project.preview().time;
    assert!(
        resumed > paused && resumed < paused + 0.3,
        "{paused} {resumed}"
    );

    project.press("animation-preview-restart");
    assert!(project.preview().playing);
    assert_eq!(project.preview().frame, Some(0));
    assert!(project.preview().time < 0.05, "{}", project.preview().time);
    assert!(close(project.playhead(), 0.0), "{}", project.playhead());

    project.press("animation-preview-pause");
    run_until_idle(&mut project.app);
    assert_eq!(project.source(), before, "previewing edits nothing");
    project.finish();
}

#[test]
fn play_ends_the_preview_and_the_panel_opens_another_when_it_stops() {
    let mut project = fixture();
    project.press("animation-preview-play");
    assert!(project.preview().playing);
    let handle = project.thread.handle();
    let owners = handle
        .with_session(|session| session.preview_owners())
        .unwrap();
    assert_eq!(owners.len(), 1);

    handle
        .with_session(|session| {
            session
                .install_play_backend(super::super::transport::Backend::default())
                .unwrap();
            assert!(session.enter_play_mode().unwrap().is_success());
        })
        .unwrap();
    run_until_idle(&mut project.app);
    let snapshot = handle.read().snapshot;
    assert!(snapshot.play_session_state.is_active());
    assert!(snapshot.animation_preview.is_none());
    handle
        .with_session(|session| assert!(session.preview_owners().is_empty()))
        .unwrap();

    handle
        .with_session(|session| {
            assert!(session.exit_play_mode().unwrap().is_success());
        })
        .unwrap();
    run_until_idle(&mut project.app);
    assert!(!project.preview().playing);
    let reopened = handle
        .with_session(|session| session.preview_owners())
        .unwrap();
    assert_eq!(reopened.len(), 1);
    assert_ne!(reopened, owners, "another preview, under another owner");

    project.press("animation-preview-play");
    assert!(project.preview().playing);
    project.press("animation-preview-pause");
    run_until_idle(&mut project.app);
    project.finish();
}

#[test]
fn scrubbing_and_selecting_a_frame_stop_the_preview_on_what_they_point_at() {
    let mut project = fixture();
    let before = project.source();

    // 0.1 of 0.6 is frame 1's start, 0.35 is inside frame 2.
    let point = project.ruler(0.35 / 0.6);
    click_at(&mut project.app, point);
    assert_eq!(project.preview().frame, Some(2));
    assert!(!project.preview().playing);
    assert!(
        project
            .text("animation-preview-frame")
            .starts_with("Frame 2 · ")
    );

    // Dragging while playing stops it and follows the pointer.
    project.press("animation-preview-play");
    project.elapse(0.01);
    assert!(project.preview().playing);
    let start = project.ruler(0.05 / 0.6);
    let end = project.ruler(0.2 / 0.6);
    pointer_frame(&mut project.app, start, true);
    assert_eq!(project.preview().frame, Some(0));
    assert!(!project.preview().playing);
    pointer_frame(&mut project.app, end, true);
    assert_eq!(project.preview().frame, Some(1));
    pointer_frame(&mut project.app, end, false);
    run_until_idle(&mut project.app);

    project.select_frame(2);
    assert_eq!(project.preview().frame, Some(2));
    assert!(
        project
            .text("animation-preview-frame")
            .starts_with("Frame 2 · ")
    );
    project.select_frame(0);
    assert_eq!(project.preview().frame, Some(0));

    // In reverse the panel still draws authored order, and points at what it draws.
    project.click("animation-direction-reverse");
    project.select_frame(1);
    assert_eq!(project.preview().frame, Some(1));
    let point = project.ruler(0.35 / 0.6);
    click_at(&mut project.app, point);
    assert_eq!(project.preview().frame, Some(2));

    project.undo();
    assert_eq!(project.source(), before, "only the direction was edited");
    project.finish();
}

#[test]
fn preview_speed_scales_playback_and_is_not_part_of_the_clip() {
    let mut project = fixture();
    let before = project.source();
    assert_eq!(project.text("animation-preview-speed"), "1");

    project.enter("animation-preview-speed", "2");
    assert_eq!(project.preview().speed, 2.0);
    assert_eq!(project.text("animation-preview-speed"), "2");

    project.press("animation-preview-play");
    project.elapse(0.07);
    // 0.07 seconds at double speed is past frame 0, which lasts 0.1.
    assert_eq!(project.preview().frame, Some(1));
    project.press("animation-preview-pause");
    run_until_idle(&mut project.app);

    for refused in ["0", "-1", "fast"] {
        project.enter("animation-preview-speed", refused);
        assert_eq!(project.preview().speed, 2.0, "{refused}");
        assert_eq!(project.text("animation-preview-speed"), "2", "{refused}");
    }
    assert_eq!(project.source(), before);

    // Editing the clip keeps the speed, and speed changes take no history.
    project.click("animation-direction-reverse");
    assert_eq!(project.preview().speed, 2.0);
    project.undo();
    assert_eq!(project.source(), before);
    assert_eq!(project.preview().speed, 2.0);
    project.finish();
}

#[test]
fn the_panel_hides_and_stops_the_preview_when_it_stops_showing_a_sprite_clip() {
    let mut project = fixture();
    project.press("animation-preview-play");
    project.elapse(0.01);
    assert!(project.preview().playing);

    asset_preview::show(&mut project.app, "animation", "assets");
    assert!(!project.preview().playing, "a hidden panel plays nothing");
    let time = project.preview().time;
    wait(&mut project.app, 1.0);
    assert_eq!(project.preview().time, time);

    asset_preview::show(&mut project.app, "assets", "animation");
    assert!(project.shown("animation-preview-play"));

    let image = hero(0);
    project
        .thread
        .handle()
        .with_session(move |session| {
            let id = session
                .snapshot()
                .assets
                .into_iter()
                .find(|asset| asset.path == image)
                .unwrap()
                .id;
            assert!(session.select_asset(&id).is_success());
        })
        .unwrap();
    run_until_idle(&mut project.app);
    let snapshot = project.thread.handle().read().snapshot;
    assert!(snapshot.animation_panel.is_none());
    assert!(snapshot.animation_preview.is_none());
    assert!(!project.shown("animation-preview-play"));
    project.finish();
}

#[test]
fn the_panel_asks_for_the_image_of_the_frame_the_preview_is_on() {
    let mut project = fixture();
    let sprites = project.sprites.clone();
    let image = {
        let store = project.app.world.resource::<UiDocumentStore>();
        store
            .get(project.entity)
            .unwrap()
            .element_handle("animation-preview-image")
            .unwrap()
    };
    let shown = |project: &SpriteProject| {
        project
            .app
            .world
            .resource::<EditorThumbnails>()
            .targets
            .iter()
            .find(|target| target.image == image)
            .map(|target| target.asset.clone())
    };
    assert_eq!(shown(&project), Some(sprites[0].0.clone()));
    project.select_frame(2);
    host_frame(&mut project.app);
    assert_eq!(shown(&project), Some(sprites[2].0.clone()));
    project.finish();
}
