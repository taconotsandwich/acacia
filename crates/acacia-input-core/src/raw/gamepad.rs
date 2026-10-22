use crate::hash::{HashMap, HashSet};

use crate::control_path::{ControlId, DeviceId};
use crate::types::{GamepadModel, GamepadStick};

#[derive(Clone)]
pub struct GamepadState {
    pub device_id: DeviceId,
    pub name: String,
    pub model: GamepadModel,
    pub connected: bool,
    pub down_this_frame: HashSet<ControlId>,
    pub held: HashSet<ControlId>,
    pub up_this_frame: HashSet<ControlId>,
    pub axes: HashMap<ControlId, f32>,
}

impl GamepadState {
    pub fn new(device_id: DeviceId, name: String, model: GamepadModel) -> Self {
        Self {
            device_id,
            name,
            model,
            connected: true,
            down_this_frame: HashSet::default(),
            held: HashSet::default(),
            up_this_frame: HashSet::default(),
            axes: HashMap::default(),
        }
    }

    pub fn disconnect(&mut self) {
        self.connected = false;
        self.down_this_frame.clear();
        self.up_this_frame.extend(self.held.drain());
        self.axes.clear();
    }

    pub fn begin_frame(&mut self) {
        self.down_this_frame.clear();
        self.up_this_frame.clear();
    }

    pub fn press(&mut self, id: ControlId) {
        self.down_this_frame.insert(id);
        self.held.insert(id);
    }

    pub fn release(&mut self, id: ControlId) {
        self.up_this_frame.insert(id);
        self.held.remove(&id);
    }

    pub fn set_axis(&mut self, id: ControlId, value: f32) {
        self.axes.insert(id, value);
    }

    pub fn is_down(&self, id: ControlId) -> bool {
        self.down_this_frame.contains(&id)
    }

    pub fn is_held(&self, id: ControlId) -> bool {
        self.held.contains(&id)
    }

    pub fn is_up(&self, id: ControlId) -> bool {
        self.up_this_frame.contains(&id)
    }

    pub fn stick(&self, stick: GamepadStick, interner: &crate::ControlPathInterner) -> [f32; 2] {
        let paths = match stick {
            GamepadStick::Left => ["Gamepad/LeftStickX", "Gamepad/LeftStickY"],
            GamepadStick::Right => ["Gamepad/RightStickX", "Gamepad/RightStickY"],
        };
        paths.map(|path| {
            interner
                .lookup(path)
                .map(|id| self.axis(ControlId(id)))
                .unwrap_or(0.0)
        })
    }

    pub fn axis(&self, id: ControlId) -> f32 {
        self.axes.get(&id).copied().unwrap_or(0.0)
    }
}

#[cfg(test)]
#[path = "../tests/raw/gamepad/mod.rs"]
mod tests;
