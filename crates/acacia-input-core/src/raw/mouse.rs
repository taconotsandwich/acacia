use crate::hash::HashSet;

use crate::control_path::ControlId;

pub struct MouseState {
    pub down_this_frame: HashSet<ControlId>,
    pub held: HashSet<ControlId>,
    pub up_this_frame: HashSet<ControlId>,
    pub position: [f32; 2],
    pub delta: [f32; 2],
    pub scroll_delta: [f32; 2],
    pub locked: bool,
    pub visible: bool,
}

impl MouseState {
    pub fn new() -> Self {
        Self {
            down_this_frame: HashSet::default(),
            held: HashSet::default(),
            up_this_frame: HashSet::default(),
            position: [0.0, 0.0],
            delta: [0.0, 0.0],
            scroll_delta: [0.0, 0.0],
            locked: false,
            visible: true,
        }
    }

    pub fn begin_frame(&mut self) {
        self.down_this_frame.clear();
        self.up_this_frame.clear();
        self.delta = [0.0, 0.0];
        self.scroll_delta = [0.0, 0.0];
    }

    pub fn press(&mut self, id: ControlId) {
        self.down_this_frame.insert(id);
        self.held.insert(id);
    }

    pub fn release(&mut self, id: ControlId) {
        self.up_this_frame.insert(id);
        self.held.remove(&id);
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
}

impl Default for MouseState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn btn(n: u32) -> ControlId {
        ControlId(n)
    }

    #[test]
    fn press_sets_down_and_held() {
        let mut m = MouseState::new();
        m.press(btn(0));
        assert!(m.is_down(btn(0)));
        assert!(m.is_held(btn(0)));
        assert!(!m.is_up(btn(0)));
    }

    #[test]
    fn release_sets_up_and_clears_held() {
        let mut m = MouseState::new();
        m.press(btn(1));
        m.release(btn(1));
        assert!(m.is_up(btn(1)));
        assert!(!m.is_held(btn(1)));
    }

    #[test]
    fn begin_frame_clears_down_up_delta_scroll() {
        let mut m = MouseState::new();
        m.press(btn(0));
        m.release(btn(0));
        m.delta = [5.0, 3.0];
        m.scroll_delta = [0.0, 2.0];
        m.begin_frame();
        assert!(!m.is_down(btn(0)));
        assert!(!m.is_up(btn(0)));
        assert_eq!(m.delta, [0.0, 0.0]);
        assert_eq!(m.scroll_delta, [0.0, 0.0]);
    }

    #[test]
    fn held_persists_across_frames() {
        let mut m = MouseState::new();
        m.press(btn(2));
        m.begin_frame();
        assert!(m.is_held(btn(2)));
        assert!(!m.is_down(btn(2)));
    }

    #[test]
    fn position_survives_begin_frame() {
        let mut m = MouseState::new();
        m.position = [100.0, 200.0];
        m.begin_frame();
        assert_eq!(m.position, [100.0, 200.0]);
    }

    #[test]
    fn defaults_visible_not_locked() {
        let m = MouseState::new();
        assert!(m.visible);
        assert!(!m.locked);
    }
}
