use crate::hash::HashSet;

use crate::control_path::ControlId;

#[derive(Clone)]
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
#[path = "../tests/raw/mouse/mod.rs"]
mod tests;
