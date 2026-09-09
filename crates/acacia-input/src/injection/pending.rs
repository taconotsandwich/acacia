use std::collections::BTreeSet;

use crate::InputResource;

use super::provider::InputQueue;

#[derive(Clone, Debug, PartialEq)]
pub enum PendingInputEvent {
    Key { name: String, pressed: bool },
    Text(String),
    Pointer([f32; 2]),
    MouseButton { name: String, pressed: bool },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PendingInput {
    keyboard_held: BTreeSet<String>,
    mouse_held: BTreeSet<String>,
    pointer_position: Option<[f32; 2]>,
    events: Vec<PendingInputEvent>,
}

impl PendingInput {
    pub fn queue_keyboard_held(&mut self, keys: &[String]) {
        let desired = keys.iter().cloned().collect::<BTreeSet<_>>();
        for key in self.keyboard_held.clone().difference(&desired) {
            self.queue_key(key, false);
        }
        for key in desired {
            self.queue_key(&key, true);
        }
    }

    pub fn queue_key(&mut self, name: &str, pressed: bool) {
        let changed = if pressed {
            self.keyboard_held.insert(name.to_owned())
        } else {
            self.keyboard_held.remove(name)
        };
        if changed {
            self.events.push(PendingInputEvent::Key {
                name: name.to_owned(),
                pressed,
            });
        }
    }

    pub fn queue_keyboard_text(&mut self, text: &str) {
        if !text.is_empty() {
            self.events.push(PendingInputEvent::Text(text.to_owned()));
        }
    }

    pub fn queue_pointer_held(&mut self, position: [f32; 2], buttons: &[String]) {
        self.queue_pointer(position);
        let desired = buttons.iter().cloned().collect::<BTreeSet<_>>();
        for button in self.mouse_held.clone().difference(&desired) {
            self.queue_mouse_button(button, false);
        }
        for button in desired {
            self.queue_mouse_button(&button, true);
        }
    }

    pub fn queue_pointer(&mut self, position: [f32; 2]) {
        if self.pointer_position == Some(position) {
            return;
        }
        self.pointer_position = Some(position);
        self.events.push(PendingInputEvent::Pointer(position));
    }

    pub fn pointer_position(&self) -> Option<[f32; 2]> {
        self.pointer_position
    }

    pub fn queue_mouse_button(&mut self, name: &str, pressed: bool) {
        let changed = if pressed {
            self.mouse_held.insert(name.to_owned())
        } else {
            self.mouse_held.remove(name)
        };
        if changed {
            if self.pointer_position.is_none() {
                self.queue_pointer([0.0, 0.0]);
            }
            self.events.push(PendingInputEvent::MouseButton {
                name: name.to_owned(),
                pressed,
            });
        }
    }

    pub fn release_all(&mut self) {
        self.queue_keyboard_held(&[]);
        for button in self.mouse_held.clone() {
            self.queue_mouse_button(&button, false);
        }
    }

    pub fn pending_event_count(&self) -> usize {
        self.events.len()
    }

    pub fn events(&self) -> &[PendingInputEvent] {
        &self.events
    }

    pub fn pointer_report(&self) -> Option<([f32; 2], Vec<&str>)> {
        let position = self.pointer_position?;
        Some((
            position,
            self.mouse_held.iter().map(String::as_str).collect(),
        ))
    }

    pub fn apply_to(
        &self,
        input: &mut InputResource,
        provider: &InputQueue,
    ) -> Result<(), crate::InputPollError> {
        provider.queue(self, input.raw_state.mouse.position);
        input.poll_tick()
    }

    pub fn finish_frame(&mut self) {
        self.events.clear();
    }
}

#[cfg(test)]
#[path = "../tests/injection.rs"]
mod tests;
