use crate::hash::{HashMap, HashSet};

use crate::control_path::{ControlId, DeviceId};
use crate::types::GamepadModel;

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

    pub fn axis(&self, id: ControlId) -> f32 {
        self.axes.get(&id).copied().unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad() -> GamepadState {
        GamepadState::new(DeviceId(0), "Test Pad".to_string(), GamepadModel::Generic)
    }

    fn btn(n: u32) -> ControlId {
        ControlId(n)
    }

    #[test]
    fn new_gamepad_is_connected() {
        assert!(pad().connected);
    }

    #[test]
    fn press_sets_down_and_held() {
        let mut g = pad();
        g.press(btn(0));
        assert!(g.is_down(btn(0)));
        assert!(g.is_held(btn(0)));
        assert!(!g.is_up(btn(0)));
    }

    #[test]
    fn release_sets_up_and_clears_held() {
        let mut g = pad();
        g.press(btn(1));
        g.release(btn(1));
        assert!(g.is_up(btn(1)));
        assert!(!g.is_held(btn(1)));
    }

    #[test]
    fn begin_frame_clears_down_and_up() {
        let mut g = pad();
        g.press(btn(2));
        g.release(btn(2));
        g.begin_frame();
        assert!(!g.is_down(btn(2)));
        assert!(!g.is_up(btn(2)));
    }

    #[test]
    fn held_persists_across_frames() {
        let mut g = pad();
        g.press(btn(3));
        g.begin_frame();
        assert!(g.is_held(btn(3)));
        assert!(!g.is_down(btn(3)));
    }

    #[test]
    fn axis_returns_zero_for_unknown() {
        let g = pad();
        assert_eq!(g.axis(btn(10)), 0.0);
    }

    #[test]
    fn set_axis_stores_value() {
        let mut g = pad();
        g.set_axis(btn(5), 0.85);
        assert!((g.axis(btn(5)) - 0.85).abs() < 1e-6);
    }

    #[test]
    fn set_axis_overwrites_previous_value() {
        let mut g = pad();
        g.set_axis(btn(5), 0.5);
        g.set_axis(btn(5), -0.3);
        assert!((g.axis(btn(5)) - (-0.3)).abs() < 1e-6);
    }
}
