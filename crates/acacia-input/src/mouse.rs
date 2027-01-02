//! The mouse read button by button, without an action map.

use acacia_core::Vector2;

use crate::device::{InputDevice, InputLayouts};
use crate::device_control::InputControlPath;
use crate::{ControlId, Input};

/// A mouse button. `Back` and `Forward` are the side buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl MouseButton {
    pub(crate) const fn path(self) -> &'static str {
        match self {
            Self::Left => "Mouse/LeftButton",
            Self::Right => "Mouse/RightButton",
            Self::Middle => "Mouse/MiddleButton",
            Self::Back => "Mouse/Button4",
            Self::Forward => "Mouse/Button5",
        }
    }
}

/// The mouse, read button by button without an action map.
pub struct Mouse;

impl Mouse {
    /// Every connected mouse read as one, as of the latest frame.
    pub fn current(input: &Input) -> MouseDevice<'_> {
        MouseDevice { input }
    }
}

/// The mouse's buttons, pointer and wheel in the latest frame.
#[derive(Clone, Copy)]
pub struct MouseDevice<'a> {
    input: &'a Input,
}

impl MouseDevice<'_> {
    /// The first mouse a provider lists.
    pub fn device(&self) -> Option<InputDevice> {
        self.input.first_device(&InputLayouts::MOUSE)
    }

    /// Whether a mouse is connected.
    pub fn is_available(&self) -> bool {
        self.input.state.has_device("Mouse")
    }

    /// Whether `button` went down this frame.
    pub fn started_this_frame(&self, button: MouseButton) -> bool {
        self.control(button)
            .is_some_and(|id| self.input.state.raw_state.mouse.is_down(id))
    }

    /// Whether `button` is down.
    pub fn is_pressed(&self, button: MouseButton) -> bool {
        self.control(button)
            .is_some_and(|id| self.input.state.raw_state.mouse.is_held(id))
    }

    /// Whether `button` went up this frame.
    pub fn canceled_this_frame(&self, button: MouseButton) -> bool {
        self.control(button)
            .is_some_and(|id| self.input.state.raw_state.mouse.is_up(id))
    }

    /// The pointer's position in the window, in pixels.
    pub fn position(&self) -> Vector2 {
        Vector2::from(self.input.state.raw_state.mouse.position)
    }

    /// How far the pointer moved this frame.
    pub fn delta(&self) -> Vector2 {
        Vector2::from(self.input.state.raw_state.mouse.delta)
    }

    /// How far the wheel turned this frame.
    pub fn scroll_delta(&self) -> Vector2 {
        Vector2::from(self.input.state.raw_state.mouse.scroll_delta)
    }

    /// The button's control, or `None` while no provider has reported it.
    fn control(&self, button: MouseButton) -> Option<ControlId> {
        InputControlPath::of_mouse_button(button).control(self.input)
    }
}
