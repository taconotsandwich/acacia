//! Pens read control by control, without an action map.

use acacia_core::Vector2;

use crate::device::{InputDevice, InputLayouts};
use crate::device_control::InputControlPath;
use crate::{Input, InputValue};

/// A pen's buttons: its tip, its eraser end and the buttons on its barrel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PenButton {
    Tip,
    Eraser,
    FirstBarrel,
    SecondBarrel,
}

impl PenButton {
    pub(crate) const fn path(self) -> &'static str {
        match self {
            Self::Tip => "Pen/Tip",
            Self::Eraser => "Pen/Eraser",
            Self::FirstBarrel => "Pen/FirstBarrel",
            Self::SecondBarrel => "Pen/SecondBarrel",
        }
    }
}

/// One pen's controls in the latest frame.
#[derive(Clone)]
pub struct PenDevice<'a> {
    input: &'a Input,
    device: InputDevice,
}

impl<'a> PenDevice<'a> {
    /// The pen `device` is, when its layout is or extends `Pen`.
    pub fn of(input: &'a Input, device: &InputDevice) -> Option<Self> {
        device.is(input, &InputLayouts::PEN).then(|| Self {
            input,
            device: device.clone(),
        })
    }

    pub fn device(&self) -> &InputDevice {
        &self.device
    }

    pub fn is_connected(&self) -> bool {
        self.device.is_connected(self.input)
    }

    pub fn name(&self) -> &str {
        self.device.name()
    }

    /// Whether `button` went down this frame.
    pub fn started_this_frame(&self, button: PenButton) -> bool {
        self.edge(button, true)
    }

    /// Whether `button` went up this frame.
    pub fn canceled_this_frame(&self, button: PenButton) -> bool {
        self.edge(button, false)
    }

    /// Whether `button` is down; the tip is down while it touches the
    /// surface.
    pub fn is_pressed(&self, button: PenButton) -> bool {
        self.value(button.path()).button()
    }

    /// Whether the pen is in range above the surface without touching it.
    pub fn is_hovering(&self) -> bool {
        self.value("Pen/Hover").button()
    }

    /// Where the pen points, in the primary window's physical pixels.
    pub fn position(&self) -> Vector2 {
        self.vector2("Pen/Position")
    }

    /// How hard the tip presses, 0 to 1.
    pub fn pressure(&self) -> f32 {
        self.axis("Pen/Pressure")
    }

    /// How far the pen leans along each axis, -1 to 1.
    pub fn tilt(&self) -> Vector2 {
        self.vector2("Pen/Tilt")
    }

    /// How far the pen has turned about its own axis, 0 to 1 of a full turn.
    pub fn twist(&self) -> f32 {
        self.axis("Pen/Twist")
    }

    fn axis(&self, path: &str) -> f32 {
        match self.value(path) {
            InputValue::Axis(value) => value,
            _ => 0.0,
        }
    }

    fn vector2(&self, path: &str) -> Vector2 {
        match self.value(path) {
            InputValue::Vector2(value) => value,
            _ => Vector2::ZERO,
        }
    }

    fn value(&self, path: &str) -> InputValue {
        let state = &self.input.state;
        state.validated_control_value(state.device_path_value(self.device.id(), path))
    }

    fn edge(&self, button: PenButton, started: bool) -> bool {
        InputControlPath::of_pen_button(button)
            .control(self.input)
            .is_some_and(|control| self.input.state.device_control_edge(self.device.id(), control, started))
    }
}

// Without `action-maps` no layout files load, so no device is a pen.
#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/pen.rs"]
mod tests;
