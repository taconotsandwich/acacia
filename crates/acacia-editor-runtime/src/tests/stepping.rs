use super::*;

#[test]
fn send_command_without_session_errors() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let err = backend
        .send_command("ChessGame", "Command", "e2e4")
        .unwrap_err();
    assert!(matches!(err, PlayError::NotActive));
}

#[test]
fn send_input_without_session_errors() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let err = backend
        .send_input(acacia_editor_play::PlayInput::Keys(vec![
            "ArrowRight".to_string(),
        ]))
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
