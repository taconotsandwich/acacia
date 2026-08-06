pub mod gamepad;
pub mod keyboard;
pub mod mouse;
pub mod touch;

use crate::hash::HashMap;

use crate::control_path::ControlId;
use crate::types::ActionValue;

pub use gamepad::GamepadState;
pub use keyboard::KeyboardState;
pub use mouse::MouseState;
pub use touch::TouchState;

pub struct RawDeviceState {
    pub keyboard: KeyboardState,
    pub mouse: MouseState,
    pub gamepads: Vec<GamepadState>,
    pub touch: TouchState,
    pub generic_controls: HashMap<ControlId, ActionValue>,
}

impl RawDeviceState {
    pub fn new() -> Self {
        Self {
            keyboard: KeyboardState::new(),
            mouse: MouseState::new(),
            gamepads: Vec::new(),
            touch: TouchState::new(),
            generic_controls: HashMap::default(),
        }
    }

    pub fn begin_frame(&mut self) {
        self.keyboard.begin_frame();
        self.mouse.begin_frame();
        for gamepad in &mut self.gamepads {
            gamepad.begin_frame();
        }
        self.touch.begin_frame();
    }

    pub fn set_generic(&mut self, id: ControlId, value: ActionValue) {
        self.generic_controls.insert(id, value);
    }

    pub fn generic(&self, id: ControlId) -> Option<ActionValue> {
        self.generic_controls.get(&id).cloned()
    }
}

impl Default for RawDeviceState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_path::{ControlId, DeviceId};
    use crate::types::GamepadModel;

    #[test]
    fn begin_frame_clears_all_sub_states() {
        let mut state = RawDeviceState::new();
        state.keyboard.press(ControlId(1));
        state.mouse.press(ControlId(0));
        state.gamepads.push(GamepadState::new(
            DeviceId(0),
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
}
