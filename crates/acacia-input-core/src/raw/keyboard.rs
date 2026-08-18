use crate::hash::HashSet;

use crate::control_path::ControlId;

pub struct KeyboardState {
    pub down_this_frame: HashSet<ControlId>,
    pub held: HashSet<ControlId>,
    pub up_this_frame: HashSet<ControlId>,
    text_this_frame: String,
}

impl KeyboardState {
    pub fn new() -> Self {
        Self {
            down_this_frame: HashSet::default(),
            held: HashSet::default(),
            up_this_frame: HashSet::default(),
            text_this_frame: String::new(),
        }
    }

    pub fn begin_frame(&mut self) {
        self.down_this_frame.clear();
        self.up_this_frame.clear();
        self.text_this_frame.clear();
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

    pub fn push_text(&mut self, value: &str) {
        self.text_this_frame.push_str(value);
    }

    pub fn text_this_frame(&self) -> &str {
        &self.text_this_frame
    }
}

impl Default for KeyboardState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u32) -> ControlId {
        ControlId(n)
    }

    #[test]
    fn press_sets_down_and_held() {
        let mut kb = KeyboardState::new();
        kb.press(key(1));
        assert!(kb.is_down(key(1)));
        assert!(kb.is_held(key(1)));
        assert!(!kb.is_up(key(1)));
    }

    #[test]
    fn release_sets_up_and_clears_held() {
        let mut kb = KeyboardState::new();
        kb.press(key(2));
        kb.release(key(2));
        assert!(kb.is_up(key(2)));
        assert!(!kb.is_held(key(2)));
    }

    #[test]
    fn begin_frame_clears_down_and_up() {
        let mut kb = KeyboardState::new();
        kb.press(key(3));
        kb.release(key(3));
        kb.begin_frame();
        assert!(!kb.is_down(key(3)));
        assert!(!kb.is_up(key(3)));
    }

    #[test]
    fn held_persists_across_frames() {
        let mut kb = KeyboardState::new();
        kb.press(key(4));
        kb.begin_frame();
        assert!(kb.is_held(key(4)));
        assert!(!kb.is_down(key(4)));
    }

    #[test]
    fn unknown_key_is_not_down_held_or_up() {
        let kb = KeyboardState::new();
        assert!(!kb.is_down(key(99)));
        assert!(!kb.is_held(key(99)));
        assert!(!kb.is_up(key(99)));
    }
}
