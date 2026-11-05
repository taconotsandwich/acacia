use super::*;
use crate::test_play_backend::{Backend, Pad, gamepad_inputs, session};

#[test]
fn a_pad_that_disconnects_lets_go_of_what_it_held_in_the_game() {
    let backend = Backend::default();
    let inputs = std::sync::Arc::clone(&backend.inputs);
    let mut session = session(backend);
    session.enter_play_mode().unwrap();
    let pad = Pad::default();
    pad.connect(100);
    pad.connect(101);
    let mut gamepads = PlayGamepads::new(Box::new(pad.clone()));
    pad.button(100, "South", true);
    pad.button(100, "East", true);
    pad.button(100, "East", false);
    pad.axis(100, "LeftStickY", 0.75);
    pad.axis(101, "RightStickX", 0.25);
    gamepads.forward(&mut session);
    inputs.lock().unwrap().clear();

    pad.disconnect(100);
    gamepads.forward(&mut session);
    let mut released = gamepad_inputs(&inputs);
    released.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(
        released,
        vec![
            (100, "LeftStickY".to_owned(), PlayGamepadValue::Axis(0.0)),
            (100, "South".to_owned(), PlayGamepadValue::Button(false)),
        ],
        "only what the pad that left still held is let go, and only on it"
    );
}
