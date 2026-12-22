use super::*;

/// Run the play setup for `project` on `app`, as Play does on entry.
fn set_up(app: &mut App, project: &std::path::Path) {
    allow_project_sources(
        app,
        &PlaySetup {
            project_root: project,
            user_paths: None,
        },
    )
    .unwrap();
}

#[test]
fn play_setup_approves_video_sources_inside_the_project() {
    let project = tempfile::tempdir().unwrap();
    let clip = project.path().join("assets/clip.webm");
    std::fs::create_dir_all(clip.parent().unwrap()).unwrap();
    std::fs::write(&clip, b"clip").unwrap();
    let outside = tempfile::tempdir().unwrap();
    let stray = outside.path().join("stray.webm");
    std::fs::write(&stray, b"stray").unwrap();
    let mut app = App::new();
    app.add_resource(VideoState::default());

    set_up(&mut app, project.path());

    let state = app.world.get_resource::<VideoState>().unwrap();
    let sources = acacia_video::engine::video_filesystem_sources(&state);
    assert!(sources.resolve(clip.to_str().unwrap()).is_some());
    assert!(sources.resolve(stray.to_str().unwrap()).is_none());
}

#[test]
fn play_setup_without_video_state_is_a_no_op() {
    let project = tempfile::tempdir().unwrap();
    let mut app = App::new();

    set_up(&mut app, project.path());

    assert!(app.world.get_resource::<VideoState>().is_none());
}
