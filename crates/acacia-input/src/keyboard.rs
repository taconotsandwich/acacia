//! Physical key state for scripts, read from the raw device state.

use crate::device::{InputDevice, InputLayouts};
use crate::device_control::InputControlPath;
use crate::raw::Key;
use crate::{ControlId, Input};

/// The keyboard, read key by key without an action map.
pub struct Keyboard;

impl Keyboard {
    /// Every connected keyboard read as one, as of the latest frame.
    pub fn current(input: &Input) -> KeyboardDevice<'_> {
        KeyboardDevice { input }
    }
}

/// A keyboard's keys in the latest frame.
///
/// Keys are physical, so [`Key::KeyW`] is the key a US layout prints W on.
/// Action maps, input contexts and UI focus don't change what it reads.
#[derive(Clone, Copy)]
pub struct KeyboardDevice<'a> {
    input: &'a Input,
}

impl KeyboardDevice<'_> {
    /// The first keyboard a provider lists.
    pub fn device(&self) -> Option<InputDevice> {
        self.input.first_device(&InputLayouts::KEYBOARD)
    }

    /// The name the keyboard shows for `key`: the character the user's
    /// layout prints on it, or the key's name when the provider names none.
    /// Empty for [`Key::None`].
    pub fn display_name(&self, key: Key) -> String {
        if key == Key::None {
            return String::new();
        }
        let path = InputControlPath::of_key(key);
        match self.device() {
            Some(device) => device.display_name(self.input, &path),
            None => self.input.state.control_display_name(None, path.as_str()),
        }
    }

    /// Whether a keyboard is connected.
    pub fn is_available(&self) -> bool {
        self.input.state.has_device("Keyboard")
    }

    /// Whether `key` went down this frame. A held key's repeats don't count.
    pub fn started_this_frame(&self, key: Key) -> bool {
        self.control(key)
            .is_some_and(|id| self.input.state.raw_state.keyboard.is_down(id))
    }

    /// Whether `key` is down.
    pub fn is_pressed(&self, key: Key) -> bool {
        self.control(key)
            .is_some_and(|id| self.input.state.raw_state.keyboard.is_held(id))
    }

    /// Whether `key` went up this frame.
    pub fn canceled_this_frame(&self, key: Key) -> bool {
        self.control(key)
            .is_some_and(|id| self.input.state.raw_state.keyboard.is_up(id))
    }

    /// The key's control, or `None` while no provider has reported it.
    fn control(&self, key: Key) -> Option<ControlId> {
        self.input.state.interner.lookup(key.path()).map(ControlId)
    }
}
