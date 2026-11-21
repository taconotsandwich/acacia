use super::*;
use acacia_editor::{
    play::ipc_backend::IpcPlayBackend, presentation::game_view::GameViewScale, state::EditorState,
};

pub(super) fn resizes(render: &RenderCoordinator) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::write(root.join("acacia.toml"), "[project]\nname = \"view-sizes\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-rendering\", \"acacia-window\"]\n").unwrap();
    acacia_gpu_test_support::play_project_on_linked_gpu(root);
    if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        let evidence = acacia_gpu_test_support::linked_gpu_evidence().expect("GPU evidence");
        acacia_benchmark_support::record_context("gpu", &format!("{evidence:?}"));
    }
    let child = std::env::var_os("ACACIA_PLAY_CHILD_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("target/acacia-dev/play-child-fixture/debug/acacia-play-child")
        });
    assert!(
        child.is_file(),
        "stage the compiled play child fixture before this GPU test"
    );
    let mut state = EditorState::default();
    state.set_project("sizes", root.display().to_string(), "Loaded");
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.set_user_paths(Some(acacia_paths::AcaciaPaths::from_root(
        root.join("editor-state"),
    )));
    session
        .install_play_backend(
            IpcPlayBackend::spawn_with_timeout(
                &child,
                crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap(),
        )
        .unwrap();
    let panel = RenderBufferMetrics::new(96, 80, 1.0);
    session
        .set_play_viewport(panel.play_viewport(session.play_viewport()))
        .unwrap();
    let startup = acacia_benchmark_support::MeasurementTimer::start();
    session.enter_play_mode().unwrap();
    startup.finish("editor.game-view.child-startup");
    session.pause_play_mode().unwrap();
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    for (index, expected) in [
        (0, (96, 80)),
        (2, (96, 54)),
        (7, (45, 80)),
        (8, (1280, 720)),
    ] {
        session.set_game_view_profile(index).unwrap();
        presented(render, &mut session, &dock, panel, expected);
    }
    session
        .upsert_game_view_custom(
            None,
            "Child",
            GameViewSize::Fixed {
                width: 64,
                height: 48,
            },
        )
        .unwrap();
    presented(render, &mut session, &dock, panel, (64, 48));
    let generation = session.play_frames().unwrap().generation();
    for scale in [
        GameViewScale::Fit,
        GameViewScale::Pixels(1.0),
        GameViewScale::Pixels(5.0),
    ] {
        session.set_game_view_scale(scale).unwrap();
        session.presentation_mut().game_view.pan = [20.0, -10.0];
        let update = tick_game_view(render, &mut session, &dock, Some(panel));
        assert_eq!(update.surfaces.play_error, None);
        assert_eq!(
            (
                session.play_viewport().width,
                session.play_viewport().height
            ),
            (64, 48)
        );
        assert_eq!(
            session.play_frames().unwrap().generation(),
            generation,
            "presentation changes never send a new present target"
        );
    }
    session.exit_play_mode().unwrap();
    drop(session);
}

fn presented(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
    panel: RenderBufferMetrics,
    expected: (u32, u32),
) {
    let update = tick_game_view(render, session, dock, Some(panel));
    assert_eq!(update.surfaces.play_error, None);
    session.step_play_mode(1).unwrap();
    let update = tick_game_view(render, session, dock, Some(panel));
    assert_eq!(update.surfaces.play_error, None);
    let (_, width, height) = render
        .capture_session_game_view(session, None, None)
        .unwrap();
    assert_eq!(
        (width, height),
        expected,
        "the child presents the selected render size"
    );
}
