//! The gamepads the editor reads for Play.
//!
//! The play child renders offscreen and opens no devices of its own, so the
//! editor reads the pads and forwards what they do. A pad reaches the game
//! whatever has focus in the editor, as it reaches a built game whatever
//! window is in front.

use std::collections::BTreeMap;

use acacia_editor::play::PlayGamepadValue;
use acacia_editor::session::EditorSession;
use acacia_input::raw::TextInputEvent;
use acacia_input::{ControlPathInterner, InputProvider, InputValue, RawInputEvent};

use acacia_editor_host::play_input::PlayInputPump;

pub struct PlayGamepads {
    provider: Box<dyn InputProvider>,
    events: Vec<RawInputEvent>,
    controls: ControlPathInterner,
    text: Vec<TextInputEvent>,
    /// The buttons down and the axes off rest on each pad, so a pad that
    /// disconnects lets go of them in the game too.
    held: BTreeMap<u32, BTreeMap<String, PlayGamepadValue>>,
    /// Whether Play was active on the previous look, so inputs buffered while
    /// the editor rested outside Play are dropped when Play starts.
    playing: Option<bool>,
}

impl PlayGamepads {
    pub fn new(provider: Box<dyn InputProvider>) -> Self {
        Self {
            provider,
            events: Vec::new(),
            controls: ControlPathInterner::new(),
            text: Vec::new(),
            held: BTreeMap::new(),
            playing: None,
        }
    }

    /// The pads of this machine, or none where it cannot read any. A game
    /// in Play sends no rumble back, so the pads are read without haptics.
    pub fn system() -> Option<Self> {
        match acacia_input::provider_gilrs::GilrsProvider::without_haptics() {
            Ok(provider) => Some(Self::new(Box::new(provider))),
            Err(error) => {
                tracing::warn!(%error, "gamepads are unavailable to Play");
                None
            }
        }
    }
}

impl PlayInputPump for PlayGamepads {
    fn forward(&mut self, session: &mut EditorSession) {
        self.provider.poll(&mut self.events, &mut self.text, &mut self.controls);
        self.text.clear();
        let playing = session.play_session_state().is_active();
        let previous = self.playing.replace(playing);
        if !playing || previous == Some(false) {
            self.events.clear();
            self.held.clear();
            return;
        }
        for event in self.events.drain(..) {
            let Some(control) = self
                .controls
                .resolve(event.control.0)
                .and_then(|path| path.strip_prefix("Gamepad/"))
            else {
                continue;
            };
            let value = match event.value {
                InputValue::Button(pressed) => PlayGamepadValue::Button(pressed),
                InputValue::Axis(value) => PlayGamepadValue::Axis(value),
                _ => continue,
            };
            let pad = event.device_id.0;
            let held = self.held.entry(pad).or_default();
            if value == PlayGamepadValue::Button(false) || value == PlayGamepadValue::Axis(0.0) {
                held.remove(control);
            } else {
                held.insert(control.to_owned(), value);
            }
            if playing {
                let _ = session.send_play_gamepad(pad, control, value);
            }
        }
        let devices = self.provider.devices();
        let gone = self
            .held
            .keys()
            .copied()
            .filter(|pad| !devices.iter().any(|device| device.id.0 == *pad))
            .collect::<Vec<_>>();
        for pad in gone {
            for (control, value) in self.held.remove(&pad).unwrap_or_default() {
                let rest = match value {
                    PlayGamepadValue::Button(_) => PlayGamepadValue::Button(false),
                    PlayGamepadValue::Axis(_) => PlayGamepadValue::Axis(0.0),
                };
                if playing {
                    let _ = session.send_play_gamepad(pad, &control, rest);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/play_gamepads.rs"]
mod tests;
