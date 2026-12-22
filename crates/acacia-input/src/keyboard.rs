//! Physical key state for scripts, read from the raw device state.

use crate::raw::{KEY_PATHS, Key};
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
        self.input.state.interner.lookup(KEY_PATHS[key as usize]).map(ControlId)
    }
}
