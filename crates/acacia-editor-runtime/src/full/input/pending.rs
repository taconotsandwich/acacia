use std::collections::BTreeSet;

use acacia_input::{ControlId, InputResource};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PendingPlayInput {
    keyboard_held: BTreeSet<String>,
    keyboard_down: BTreeSet<String>,
    keyboard_up: BTreeSet<String>,
    keyboard_deferred_up: BTreeSet<String>,
    keyboard_text: String,
    mouse_held: BTreeSet<String>,
    mouse_down: BTreeSet<String>,
    mouse_up: BTreeSet<String>,
    mouse_deferred_up: BTreeSet<String>,
    mouse_position: Option<[f32; 2]>,
}

impl PendingPlayInput {
    pub(super) fn queue_keyboard_held(&mut self, keys: &[String]) {
        let desired = keys.iter().cloned().collect::<BTreeSet<_>>();
        let newly_pressed: Vec<String> = desired.difference(&self.keyboard_held).cloned().collect();
        for key in newly_pressed {
            self.keyboard_deferred_up.remove(&key);
            self.keyboard_down.insert(key.clone());
            self.keyboard_held.insert(key.clone());
        }
        let current = self.keyboard_held.clone();
        for key in current.difference(&desired) {
            if self.keyboard_down.contains(key) {
                self.keyboard_deferred_up.insert(key.clone());
            } else {
                self.keyboard_up.insert(key.clone());
                self.keyboard_held.remove(key);
            }
        }
    }

    pub(super) fn queue_keyboard_text(&mut self, text: &str) {
        self.keyboard_text.push_str(text);
    }

    pub(super) fn queue_pointer_held(&mut self, position: [f32; 2], buttons: &[String]) {
        let desired = buttons.iter().cloned().collect::<BTreeSet<_>>();
        self.mouse_position = Some(position);
        let newly_pressed: Vec<String> = desired.difference(&self.mouse_held).cloned().collect();
        for button in newly_pressed {
            self.mouse_deferred_up.remove(button.as_str());
            self.mouse_down.insert(button.clone());
            self.mouse_held.insert(button.clone());
        }
        let current = self.mouse_held.clone();
        for button in current.difference(&desired) {
            if self.mouse_down.contains(button) {
                self.mouse_deferred_up.insert(button.clone());
            } else {
                self.mouse_up.insert(button.clone());
                self.mouse_held.remove(button);
            }
        }
    }

    pub(super) fn pending_event_count(&self) -> usize {
        self.keyboard_down.len()
            + self.keyboard_up.len()
            + self.keyboard_deferred_up.len()
            + self.mouse_down.len()
            + self.mouse_up.len()
            + self.mouse_deferred_up.len()
            + usize::from(!self.keyboard_text.is_empty())
            + usize::from(self.mouse_position.is_some())
    }

    pub(super) fn apply_to(&mut self, input: &mut InputResource) {
        input.raw_state.begin_frame();

        if let Some(position) = self.mouse_position {
            let previous = input.raw_state.mouse.position;
            input.raw_state.mouse.position = position;
            input.raw_state.mouse.delta = [position[0] - previous[0], position[1] - previous[1]];
        }

        input.raw_state.keyboard.held.clear();
        for key in &self.keyboard_held {
            let id = keyboard_control_id(input, key);
            input.raw_state.keyboard.held.insert(id);
        }
        for key in &self.keyboard_down {
            let id = keyboard_control_id(input, key);
            input.raw_state.keyboard.down_this_frame.insert(id);
        }
        for key in &self.keyboard_up {
            let id = keyboard_control_id(input, key);
            input.raw_state.keyboard.up_this_frame.insert(id);
        }
        if !self.keyboard_text.is_empty() {
            input.raw_state.keyboard.push_text(&self.keyboard_text);
        }

        input.raw_state.mouse.held.clear();
        for button in &self.mouse_held {
            let id = mouse_control_id(input, button);
            input.raw_state.mouse.held.insert(id);
        }
        for button in &self.mouse_down {
            let id = mouse_control_id(input, button);
            input.raw_state.mouse.down_this_frame.insert(id);
        }
        for button in &self.mouse_up {
            let id = mouse_control_id(input, button);
            input.raw_state.mouse.up_this_frame.insert(id);
        }

        input.resolve_current_raw_state();
        self.keyboard_down.clear();
        self.keyboard_up.clear();
        self.keyboard_text.clear();
        self.mouse_down.clear();
        self.mouse_up.clear();
        self.mouse_position = None;
        for key in std::mem::take(&mut self.keyboard_deferred_up) {
            self.keyboard_held.remove(&key);
            self.keyboard_up.insert(key);
        }
        for button in std::mem::take(&mut self.mouse_deferred_up) {
            self.mouse_held.remove(&button);
            self.mouse_up.insert(button);
        }
    }
}

fn keyboard_control_id(input: &mut InputResource, key: &str) -> ControlId {
    ControlId(input.interner.intern(&format!("Keyboard/{key}")))
}

fn mouse_control_id(input: &mut InputResource, button: &str) -> ControlId {
    ControlId(input.interner.intern(&format!("Mouse/{button}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_play_input_preserves_click_edges_until_frame_apply() {
        let mut input = InputResource::new();
        let mut pending = PendingPlayInput::default();

        pending.queue_pointer_held([10.0, 20.0], &["LeftButton".to_string()]);
        pending.queue_pointer_held([10.0, 20.0], &[]);

        assert_eq!(
            pending.pending_event_count(),
            3,
            "position, down edge, and deferred up edge must all remain queued"
        );

        pending.apply_to(&mut input);
        let left = ControlId(input.interner.lookup("Mouse/LeftButton").unwrap());

        assert_eq!(input.raw_state.mouse.position, [10.0, 20.0]);
        assert!(
            input.raw_state.mouse.is_down(left),
            "quick click still exposes down edge"
        );
        assert!(
            input.raw_state.mouse.is_held(left),
            "quick click keeps a pressed frame before release"
        );
        assert!(
            !input.raw_state.mouse.is_up(left),
            "quick click release must not collapse into the down frame"
        );
        assert_eq!(pending.pending_event_count(), 1);

        pending.apply_to(&mut input);
        assert!(
            input.raw_state.mouse.is_up(left),
            "quick click exposes release on the following frame"
        );
        assert!(
            !input.raw_state.mouse.is_held(left),
            "quick click is not held after release"
        );
        assert_eq!(pending.pending_event_count(), 0);
    }

    #[test]
    fn pending_play_input_holds_keyboard_without_repeating_edges() {
        let mut input = InputResource::new();
        let mut pending = PendingPlayInput::default();

        pending.queue_keyboard_held(&["W".to_string()]);
        pending.apply_to(&mut input);
        let w = ControlId(input.interner.lookup("Keyboard/W").unwrap());
        assert!(input.raw_state.keyboard.is_down(w));
        assert!(input.raw_state.keyboard.is_held(w));

        pending.apply_to(&mut input);
        assert!(
            !input.raw_state.keyboard.is_down(w),
            "held key must not repeat down edge without a new key transition"
        );
        assert!(input.raw_state.keyboard.is_held(w));

        pending.queue_keyboard_held(&[]);
        pending.apply_to(&mut input);
        assert!(input.raw_state.keyboard.is_up(w));
        assert!(!input.raw_state.keyboard.is_held(w));
    }

    #[test]
    fn pending_play_input_splits_fast_keyboard_tap_across_frames() {
        let mut input = InputResource::new();
        let mut pending = PendingPlayInput::default();

        pending.queue_keyboard_held(&["Space".to_string()]);
        pending.queue_keyboard_held(&[]);
        pending.apply_to(&mut input);
        let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());

        assert!(input.raw_state.keyboard.is_down(space));
        assert!(input.raw_state.keyboard.is_held(space));
        assert!(!input.raw_state.keyboard.is_up(space));
        assert_eq!(pending.pending_event_count(), 1);

        pending.apply_to(&mut input);
        assert!(input.raw_state.keyboard.is_up(space));
        assert!(!input.raw_state.keyboard.is_held(space));
        assert_eq!(pending.pending_event_count(), 0);
    }

    #[test]
    fn pending_play_input_applies_text_for_one_frame() {
        let mut input = InputResource::new();
        let mut pending = PendingPlayInput::default();

        pending.queue_keyboard_text("Hero");
        pending.apply_to(&mut input);
        assert_eq!(input.raw_state.keyboard.text_this_frame(), "Hero");
        assert_eq!(pending.pending_event_count(), 0);

        pending.apply_to(&mut input);
        assert_eq!(input.raw_state.keyboard.text_this_frame(), "");
    }
}
