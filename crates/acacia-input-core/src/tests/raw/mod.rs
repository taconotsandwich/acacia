use super::*;
use crate::control_path::{ControlId, InputDeviceId};
use crate::types::GamepadModel;

#[test]
fn begin_frame_clears_all_sub_states() {
    let mut state = RawDeviceState::new();
    state.keyboard.press(ControlId(1));
    state.mouse.press(ControlId(0));
    state.gamepads.push(GamepadState::new(
        InputDeviceId(0),
        "Pad".to_string(),
        GamepadModel::Generic,
    ));
    state.gamepads[0].press(ControlId(10));

    state.begin_frame();

    assert!(!state.keyboard.is_down(ControlId(1)));
    assert!(!state.mouse.is_down(ControlId(0)));
    assert!(!state.gamepads[0].is_down(ControlId(10)));
}

#[test]
fn default_creates_empty_state() {
    let state = RawDeviceState::default();
    assert!(state.gamepads.is_empty());
}
