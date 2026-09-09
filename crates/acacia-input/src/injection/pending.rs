use std::collections::BTreeSet;

use crate::{ControlId, InputResource};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PendingInput {
    keyboard_held: BTreeSet<String>,
    keyboard_down: BTreeSet<String>,
    keyboard_up: BTreeSet<String>,
    keyboard_deferred_up: BTreeSet<String>,
    keyboard_text: String,
    mouse_held: BTreeSet<String>,
    mouse_down: BTreeSet<String>,
    mouse_up: BTreeSet<String>,
    mouse_deferred_up: BTreeSet<String>,
    /// A move queued this frame, if the agent moved the pointer.
    mouse_position: Option<[f32; 2]>,
    /// Where the pointer is, which outlives the frame that moved it: a button
    /// released a frame after it was pressed still happens under the cursor.
    /// `None` until an agent has pointed at all.
    pointer_position: Option<[f32; 2]>,
}

impl PendingInput {
    pub fn pointer_position(&self) -> Option<[f32; 2]> {
        self.pointer_position
    }

    pub fn queue_keyboard_held(&mut self, keys: &[String]) {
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

    pub fn queue_keyboard_text(&mut self, text: &str) {
        self.keyboard_text.push_str(text);
    }

    pub fn queue_pointer_held(&mut self, position: [f32; 2], buttons: &[String]) {
        let desired = buttons.iter().cloned().collect::<BTreeSet<_>>();
        self.mouse_position = Some(position);
        self.pointer_position = Some(position);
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

    pub fn pending_event_count(&self) -> usize {
        self.keyboard_down.len()
            + self.keyboard_up.len()
            + self.keyboard_deferred_up.len()
            + self.mouse_down.len()
            + self.mouse_up.len()
            + self.mouse_deferred_up.len()
            + usize::from(!self.keyboard_text.is_empty())
            + usize::from(self.mouse_position.is_some())
    }

    /// The report a window backend would have produced for this frame: where
    /// the pointer is and which buttons it holds. `None` until an agent has
    /// pointed at all, so a session that never points reports no pointer.
    pub fn pointer_report(&self) -> Option<([f32; 2], Vec<&str>)> {
        let position = self.pointer_position?;
        Some((
            position,
            self.mouse_held.iter().map(String::as_str).collect(),
        ))
    }

    pub fn apply_to(&mut self, input: &mut InputResource) {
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

        #[cfg(feature = "action-maps")]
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
#[path = "../tests/injection.rs"]
mod tests;
