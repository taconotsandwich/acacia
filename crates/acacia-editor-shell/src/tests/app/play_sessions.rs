use super::*;

#[test]
fn play_step_gates_separate_running_from_paused() {
    // The timer steps only while the play session is actively running.
    assert!(play_should_step_state(PlaySessionState::Playing));
    assert!(!play_should_step_state(PlaySessionState::Paused));
    assert!(!play_should_step_state(PlaySessionState::Stopped));
    assert!(!play_should_step_state(PlaySessionState::Failed));

    // A single Step advances exactly from Paused, so it never races the
    // timer's own per-tick step.
    assert!(play_can_step_one_state(PlaySessionState::Paused));
    assert!(!play_can_step_one_state(PlaySessionState::Playing));
    assert!(!play_can_step_one_state(PlaySessionState::Stopped));
    assert!(!play_can_step_one_state(PlaySessionState::Failed));

    for state in [
        PlaySessionState::Stopped,
        PlaySessionState::Starting,
        PlaySessionState::Playing,
        PlaySessionState::Paused,
        PlaySessionState::Stepping,
        PlaySessionState::Stopping,
        PlaySessionState::Failed,
    ] {
        assert!(
            !(play_should_step_state(state) && play_can_step_one_state(state)),
            "clock-step and manual-step must not both be live ({state:?})"
        );
    }
}

#[test]
fn viewport_consumes_play_snapshot_for_every_active_play_state() {
    for state in [
        PlaySessionState::Starting,
        PlaySessionState::Playing,
        PlaySessionState::Paused,
        PlaySessionState::Stepping,
        PlaySessionState::Stopping,
    ] {
        assert!(
            viewport_should_consume_play_snapshot(state),
            "Viewport must consume live play snapshots while {state:?}"
        );
    }

    assert!(!viewport_should_consume_play_snapshot(
        PlaySessionState::Stopped
    ));
    assert!(!viewport_should_consume_play_snapshot(
        PlaySessionState::Failed
    ));
}

#[test]
fn play_session_state_drives_transport_lifecycle() {
    assert!(PlaySessionState::Stopped.can_enter());
    assert!(PlaySessionState::Failed.can_enter());
    assert!(!PlaySessionState::Playing.can_enter());

    assert!(!PlaySessionState::Stopped.can_stop());
    assert!(PlaySessionState::Starting.can_stop());
    assert!(PlaySessionState::Playing.can_stop());
    assert!(PlaySessionState::Paused.can_stop());
    assert!(PlaySessionState::Stepping.can_stop());
    assert!(PlaySessionState::Stopping.can_stop());
    assert!(!PlaySessionState::Failed.can_stop());

    assert_eq!(
        PlaySessionState::Playing.toggled_pause(),
        Some(PlaySessionState::Paused)
    );
    assert_eq!(
        PlaySessionState::Paused.toggled_pause(),
        Some(PlaySessionState::Playing)
    );
    assert_eq!(PlaySessionState::Stopped.toggled_pause(), None);

    assert!(play_should_step_state(PlaySessionState::Playing));
    assert!(!play_should_step_state(PlaySessionState::Paused));
    assert!(play_can_step_one_state(PlaySessionState::Paused));
    assert!(!play_can_step_one_state(PlaySessionState::Playing));
    assert_eq!(
        play_session_state_label(PlaySessionState::Stepping),
        "Stepping"
    );
}

#[test]
fn play_chrome_state_exposes_exact_transport_capabilities() {
    let stopped = play_chrome_state(PlaySessionState::Stopped);
    assert_eq!(
        stopped,
        PlayChromeState {
            playing: false,
            paused: false,
            can_enter: true,
            can_stop: false,
            can_pause: false,
            can_step: false,
            label: "Stopped",
        }
    );

    let starting = play_chrome_state(PlaySessionState::Starting);
    assert!(starting.playing);
    assert!(starting.can_stop);
    assert!(!starting.can_enter);
    assert!(!starting.can_pause);
    assert!(!starting.can_step);
    assert_eq!(starting.label, "Starting");

    let playing = play_chrome_state(PlaySessionState::Playing);
    assert!(playing.playing);
    assert!(playing.can_stop);
    assert!(playing.can_pause);
    assert!(!playing.can_step);
    assert_eq!(playing.label, "Playing");

    let paused = play_chrome_state(PlaySessionState::Paused);
    assert!(paused.playing);
    assert!(paused.paused);
    assert!(paused.can_stop);
    assert!(paused.can_pause);
    assert!(paused.can_step);
    assert_eq!(paused.label, "Paused");

    let stepping = play_chrome_state(PlaySessionState::Stepping);
    assert!(stepping.playing);
    assert!(stepping.can_stop);
    assert!(!stepping.can_pause);
    assert!(!stepping.can_step);
    assert_eq!(stepping.label, "Stepping");

    let failed = play_chrome_state(PlaySessionState::Failed);
    assert!(!failed.playing);
    assert!(failed.can_enter);
    assert!(!failed.can_stop);
    assert!(!failed.can_pause);
    assert!(!failed.can_step);
    assert_eq!(failed.label, "Failed");
}

#[test]
fn editor_application_is_the_sole_lifecycle_root() {
    let app_root = include_str!("../../app.rs")
        .split("\n#[cfg(test)]\nmod tests;")
        .next()
        .expect("app root source prefix");
    let application = include_str!("../../app/application.rs");
    let app_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");

    assert!(
        app_root.contains("mod application;"),
        "app root must register the cohesive application lifecycle module"
    );
    assert!(
        app_root.contains("use self::application::EditorApplication;")
            && app_root.contains("match EditorApplication::new() {")
            && app_root.contains("application.run()"),
        "public app entry point must delegate exclusively to EditorApplication"
    );
    assert!(
        !app_root.contains("MainWindow::new()?")
            && !app_root.contains("LiveEndpoint::start(")
            && !app_root.contains("window.run()"),
        "the app facade must not retain lifecycle ownership"
    );
    assert!(
        !app_dir.join("bootstrap.rs").exists()
            && !app_dir.join("startup_context.rs").exists()
            && !app_root.contains("mod bootstrap;")
            && !app_root.contains("mod startup_context;"),
        "the atomic lifecycle cutover must not retain split bootstrap or startup-context layers"
    );
    assert!(
        application
            .matches("pub(super) struct EditorApplication")
            .count()
            == 1
            && application.contains("impl EditorApplication {")
            && application.contains("pub(super) fn new()")
            && application.contains("pub(super) fn run(mut self)"),
        "one concrete EditorApplication must own construction and execution"
    );
    assert!(
        application.contains("let window = MainWindow::new()?;")
            && application.contains("let (host, session) = build_startup_editor(")
            && application.contains("LiveEndpoint::start(")
            && application.contains("window\n            .run()"),
        "EditorApplication must own startup, remote control, and the UI run loop"
    );
    assert!(
        application.contains("self.shutdown();\n        result")
            && application.contains("impl Drop for EditorApplication")
            && application.contains("self.shutdown();"),
        "normal and fallback teardown must converge on the same application shutdown"
    );
    assert!(
        application.contains("state: Option<ApplicationState>")
            && application.contains("window: Option<MainWindow>")
            && application.contains("live_endpoint: Option<LiveEndpoint>"),
        "the application aggregate must retain its lifecycle-owned state"
    );
    assert!(
        application.contains(".install_play_backend(PlayChild::spawn())"),
        "the session must uniquely own the play child that serves the visible runtime"
    );
    assert!(
        application.contains(
            "sync_play_session_state(\n            &window,\n            ui.floating_windows(),\n            session.borrow().play_session_state(),\n        )"
        ),
        "the shell must project play state from the session"
    );
    assert!(
        !application.contains("Rc::new(RefCell::new(PlaySessionState::Stopped))")
            && !application.contains("Rc<RefCell<PlayChild>>")
            && !application.contains("Rc<RefCell<EditorApplication>>"),
        "the shell must not create a second play authority"
    );
}

#[test]
fn game_view_keyboard_bridge_separates_text_from_key_names() {
    assert_eq!(play_key_name("w").as_deref(), Some("W"));
    assert_eq!(play_key_name("7").as_deref(), Some("Alpha7"));
    assert_eq!(play_key_name("Return").as_deref(), Some("Enter"));
    assert_eq!(play_key_name("Hero"), None);

    assert_eq!(play_text_input("Hero").as_deref(), Some("Hero"));
    assert_eq!(play_text_input("w").as_deref(), Some("w"));
    assert_eq!(play_text_input(" ").as_deref(), Some(" "));
    assert_eq!(play_text_input("Return"), None);
    assert_eq!(play_text_input("\n"), None);
}
