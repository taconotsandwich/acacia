pub mod gamepad;
pub mod keyboard;
pub mod keys;
pub mod mouse;
pub mod touch;

use crate::hash::{HashMap, HashSet};

use crate::control_path::{ControlId, DeviceId};
use crate::types::ActionValue;
use crate::types::GamepadModel;

pub use gamepad::GamepadState;
pub use keyboard::{KeyboardState, TextComposition, TextInputEvent};
pub use keys::KEY_NAMES;
pub use mouse::MouseState;
pub use touch::TouchState;

#[derive(Clone)]
pub struct RawDeviceState {
    pub keyboard: KeyboardState,
    pub mouse: MouseState,
    pub gamepads: Vec<GamepadState>,
    pub touch: TouchState,
    pub generic_controls: HashMap<ControlId, ActionValue>,
    pub generic_started: HashSet<ControlId>,
    pub generic_canceled: HashSet<ControlId>,
}

impl RawDeviceState {
    pub fn new() -> Self {
        Self {
            keyboard: KeyboardState::new(),
            mouse: MouseState::new(),
            gamepads: Vec::new(),
            touch: TouchState::new(),
            generic_controls: HashMap::default(),
            generic_started: HashSet::default(),
            generic_canceled: HashSet::default(),
        }
    }

    pub fn connect_gamepad(&mut self, device_id: DeviceId, name: String, model: GamepadModel) {
        if let Some(gamepad) = self
            .gamepads
            .iter_mut()
            .find(|gamepad| gamepad.device_id == device_id)
        {
            gamepad.name = name;
            gamepad.model = model;
            gamepad.connected = true;
        } else {
            self.gamepads
                .push(GamepadState::new(device_id, name, model));
        }
    }

    pub fn disconnect_gamepad(&mut self, device_id: DeviceId) {
        if let Some(gamepad) = self
            .gamepads
            .iter_mut()
            .find(|gamepad| gamepad.device_id == device_id)
        {
            gamepad.disconnect();
        }
    }

    pub fn begin_frame(&mut self) {
        self.generic_started.clear();
        self.generic_canceled.clear();
        self.keyboard.begin_frame();
        self.mouse.begin_frame();
        for gamepad in &mut self.gamepads {
            gamepad.begin_frame();
        }
        self.touch.begin_frame();
    }

    pub fn set_generic(&mut self, id: ControlId, value: ActionValue) {
        let before = self
            .generic_controls
            .get(&id)
            .is_some_and(ActionValue::as_bool);
        let after = value.as_bool();
        if after && !before {
            self.generic_started.insert(id);
        }
        if before && !after {
            self.generic_canceled.insert(id);
        }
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
#[path = "../tests/raw/mod.rs"]
mod tests;
