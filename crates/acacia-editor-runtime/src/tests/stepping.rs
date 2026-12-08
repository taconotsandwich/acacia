use super::*;

#[test]
fn send_command_without_session_errors() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let err = backend.send_command("ChessGame", "Command", "e2e4").unwrap_err();
    assert!(matches!(err, PlayError::NotActive));
}

#[test]
fn send_input_without_session_errors() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let err = backend
        .send_input(acacia_editor_play::PlayInput::Keys(vec!["ArrowRight".to_string()]))
        .unwrap_err();
    assert!(matches!(err, PlayError::NotActive));
}

#[test]
fn controlled_timestep_rejects_non_physical_values_exactly() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let PlayError::Backend(message) = backend
        .set_controlled_clock(ControlledClock {
            frame_delta_secs: 0.0,
            fixed_delta_secs: Some(0.0),
        })
        .expect_err("a zero runtime timestep must be rejected")
    else {
        panic!("zero timestep must produce a backend validation error");
    };
    assert_eq!(
        message,
        "controlled runtime frame delta must be finite and between 0.00001 and 0.1 seconds, found 0"
    );
}

#[test]
fn active_session_updates_screen_rejects_late_present_and_commands_without_scripts() {
    let project = no_package_project();
    let world = node_world_at(1.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(&world, project.path()).unwrap();

    assert!(!backend.scripts_loaded());

    let cmd_err = backend.send_command("Game.Test", "Command", "go").unwrap_err();
    assert!(
        cmd_err.to_string().contains("no managed scripts are running"),
        "{cmd_err}"
    );

    let target = acacia_editor_play::PresentTarget {
        ring_path: project.path().join("frame-ring"),
        descriptor: acacia_editor_play::FrameDescriptor::new(1, 320, 240).unwrap(),
        scale: 1.0,
    };
    let present_err = backend.set_present(target).unwrap_err();
    assert!(present_err.to_string().contains("without a Game View"), "{present_err}");

    let requested = PlayViewport {
        width: 640,
        height: 360,
        scale_factor: 2.0,
        focused: false,
    };
    backend.set_viewport(requested).unwrap();
    let state = backend
        .session
        .as_ref()
        .unwrap()
        .app
        .world
        .resource::<acacia_window::WindowState>();
    assert_eq!(state.width, 640);
    assert_eq!(state.height, 360);
    assert_eq!(state.scale_factor, 2.0);
    assert!(!state.focused);
}

#[test]
fn setup_scripting_returns_none_without_managed_assembly() {
    let scripts_dir = tempfile::tempdir().unwrap();
    let mut app = RuntimePlayBackend::build_app();
    let state = RuntimePlayBackend::setup_scripting(&mut app, scripts_dir.path(), &[]).unwrap();
    assert!(state.is_none());
}
