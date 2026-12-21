use std::collections::{BTreeMap, BTreeSet};

use crate::engine::InputState;

use super::provider::InputQueue;

#[derive(Clone, Debug, PartialEq)]
pub enum PendingInputEvent {
    Key {
        name: String,
        pressed: bool,
    },
    Text(String),
    KeyText(String),
    /// The input method opened a composition.
    CompositionStarted,
    /// The composition's uncommitted preedit changed. `selection` is a byte
    /// range inside `text`.
    CompositionUpdated {
        text: String,
        selection: Option<(usize, usize)>,
    },
    /// The composition ended without committing what it still held.
    CompositionEnded,
    Pointer([f32; 2]),
    MouseButton {
        name: String,
        pressed: bool,
    },
    Wheel([f32; 2]),
    /// Raw mouse motion, apart from the pointer: what a held cursor reports.
    Motion([f32; 2]),
    GamepadButton {
        device: u32,
        name: String,
        pressed: bool,
    },
    GamepadAxis {
        device: u32,
        name: String,
        value: f32,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
struct PendingGamepad {
    held: BTreeSet<String>,
    axes: BTreeMap<String, f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PendingInput {
    keyboard_held: BTreeSet<String>,
    mouse_held: BTreeSet<String>,
    pointer_position: Option<[f32; 2]>,
    scroll: [f32; 2],
    motion: [f32; 2],
    gamepads: BTreeMap<u32, PendingGamepad>,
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

    /// Queue a press with its text, including repeated presses.
    pub fn queue_key_text(&mut self, key: &str, text: &str) {
        self.keyboard_held.insert(key.to_owned());
        self.events.push(PendingInputEvent::KeyText(text.to_owned()));
        self.events.push(PendingInputEvent::Key {
            name: key.to_owned(),
            pressed: true,
        });
    }

    pub fn queue_keyboard_text(&mut self, text: &str) {
        if !text.is_empty() {
            self.events.push(PendingInputEvent::Text(text.to_owned()));
        }
    }

    /// The input method opened a composition, as a platform reports it
    /// before the first preedit.
    pub fn queue_composition_started(&mut self) {
        self.events.push(PendingInputEvent::CompositionStarted);
    }

    /// The composition's preedit is now `text`, with `selection` a byte range
    /// inside it. The caller checks the range.
    pub fn queue_composition_updated(&mut self, text: &str, selection: Option<(usize, usize)>) {
        self.events.push(PendingInputEvent::CompositionUpdated {
            text: text.to_owned(),
            selection,
        });
    }

    /// The composition ended without committing what it still held.
    pub fn queue_composition_ended(&mut self) {
        self.events.push(PendingInputEvent::CompositionEnded);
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

    pub fn scroll_after(&self, delta: [f32; 2]) -> [f32; 2] {
        [self.scroll[0] + delta[0], self.scroll[1] + delta[1]]
    }

    pub fn queue_scroll(&mut self, delta: [f32; 2]) {
        self.scroll = self.scroll_after(delta);
        self.events.push(PendingInputEvent::Wheel(delta));
    }

    pub fn motion_after(&self, delta: [f32; 2]) -> [f32; 2] {
        [self.motion[0] + delta[0], self.motion[1] + delta[1]]
    }

    /// Raw mouse motion for this frame. It moves no pointer; the frame's
    /// `Mouse/Delta` is the motion queued for it.
    pub fn queue_mouse_motion(&mut self, delta: [f32; 2]) {
        self.motion = self.motion_after(delta);
        self.events.push(PendingInputEvent::Motion(delta));
    }

    pub fn queue_gamepad_button(&mut self, device: u32, name: &str, pressed: bool) {
        let gamepad = self.gamepads.entry(device).or_default();
        let changed = if pressed {
            gamepad.held.insert(name.to_owned())
        } else {
            gamepad.held.remove(name)
        };
        if changed {
            self.events.push(PendingInputEvent::GamepadButton {
                device,
                name: name.to_owned(),
                pressed,
            });
        }
    }

    pub fn queue_gamepad_axis(&mut self, device: u32, name: &str, value: f32) {
        self.gamepads
            .entry(device)
            .or_default()
            .axes
            .insert(name.to_owned(), value);
        self.events.push(PendingInputEvent::GamepadAxis {
            device,
            name: name.to_owned(),
            value,
        });
    }

    pub fn release_all(&mut self) {
        self.queue_keyboard_held(&[]);
        for button in self.mouse_held.clone() {
            self.queue_mouse_button(&button, false);
        }
        for (device, gamepad) in self.gamepads.clone() {
            for button in gamepad.held {
                self.queue_gamepad_button(device, &button, false);
            }
            for (axis, value) in gamepad.axes {
                if value != 0.0 {
                    self.queue_gamepad_axis(device, &axis, 0.0);
                }
            }
        }
    }

    pub fn pending_event_count(&self) -> usize {
        self.events.len()
    }

    pub fn events(&self) -> &[PendingInputEvent] {
        &self.events
    }

    pub fn gamepad_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.gamepads.keys().copied()
    }

    pub fn apply_to(&self, input: &InputState, provider: &InputQueue) {
        provider.queue(self, input.raw_state.mouse.position, input.text_input_claimed());
    }

    pub fn finish_frame(&mut self) {
        self.events.clear();
        self.scroll = [0.0, 0.0];
        self.motion = [0.0, 0.0];
    }
}

#[cfg(test)]
#[path = "../tests/injection.rs"]
mod tests;
