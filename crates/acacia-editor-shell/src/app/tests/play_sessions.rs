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
fn play_failures_remain_stoppable_while_backend_cleanup_is_pending() {
    let cleanup_pending = play_failure_state(true);
    assert_eq!(cleanup_pending, PlaySessionState::Stopping);
    assert!(cleanup_pending.can_stop());
    assert!(!cleanup_pending.can_enter());
    assert!(!play_should_step_state(cleanup_pending));

    let ownership_released = play_failure_state(false);
    assert_eq!(ownership_released, PlaySessionState::Failed);
    assert!(!ownership_released.can_stop());
    assert!(ownership_released.can_enter());
}

#[test]
fn play_cleanup_failures_preserve_backend_errors_and_ownership_mismatch() {
    assert_eq!(
        play_cleanup_failure(
            "exit-play",
            Some("managed drain timed out".to_string()),
            true,
        ),
        Some("exit-play cleanup failed: managed drain timed out".to_string())
    );
    assert_eq!(
        play_cleanup_failure("enter-play", None, true),
        Some("enter-play cleanup did not release the runtime session".to_string())
    );
    assert_eq!(play_cleanup_failure("exit-play", None, false), None);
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
fn app_bootstrap_lifecycle_is_split_from_app_root() {
    let app_root = include_str!("../../app.rs")
        .split("\n#[cfg(test)]\nmod tests;")
        .next()
        .expect("app root source prefix");
    let bootstrap = include_str!("../bootstrap.rs");

    assert!(
        app_root.contains("mod bootstrap;"),
        "app root must register a focused bootstrap module"
    );
    assert!(
        app_root.contains("bootstrap::run()"),
        "public app entry point must delegate to bootstrap"
    );
    assert!(
        !app_root.contains("let startup = create_startup_context()?;"),
        "app root must not own editor startup lifecycle"
    );
    assert!(
        !app_root.contains("window.run()?;"),
        "app root must not own the UI run loop"
    );
    assert!(
        bootstrap.contains("pub(super) fn run()"),
        "bootstrap module must own the app lifecycle entry point"
    );
    assert!(
        bootstrap.contains("let startup = create_startup_context()?;"),
        "bootstrap module must own startup context creation"
    );
    assert!(
        bootstrap.contains("window.run()?;"),
        "bootstrap module must own the UI run loop"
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
