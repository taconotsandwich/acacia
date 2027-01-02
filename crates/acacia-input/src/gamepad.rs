//! Gamepads read button by button and axis by axis, without an action map.

use acacia_core::Vector2;

use crate::device::{InputDevice, InputLayouts};
use crate::device_control::InputControlPath;
use crate::types::GamepadStick;
use crate::{Input, InputValue};

/// A gamepad button by its position: `South` is the bottom face button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GamepadButton {
    South,
    East,
    North,
    West,
    LeftBumper,
    RightBumper,
    Select,
    Start,
    LeftStickPress,
    RightStickPress,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    Guide,
}

impl GamepadButton {
    pub(crate) const fn path(self) -> &'static str {
        match self {
            Self::South => "Gamepad/South",
            Self::East => "Gamepad/East",
            Self::North => "Gamepad/North",
            Self::West => "Gamepad/West",
            Self::LeftBumper => "Gamepad/LeftBumper",
            Self::RightBumper => "Gamepad/RightBumper",
            Self::Select => "Gamepad/Select",
            Self::Start => "Gamepad/Start",
            Self::LeftStickPress => "Gamepad/LeftStickPress",
            Self::RightStickPress => "Gamepad/RightStickPress",
            Self::DpadUp => "Gamepad/DpadUp",
            Self::DpadDown => "Gamepad/DpadDown",
            Self::DpadLeft => "Gamepad/DpadLeft",
            Self::DpadRight => "Gamepad/DpadRight",
            Self::Guide => "Gamepad/Guide",
        }
    }
}

/// A gamepad axis: one direction of a stick, a trigger or the d-pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GamepadAxis {
    LeftStickX,
    LeftStickY,
    RightStickX,
    RightStickY,
    LeftTrigger,
    RightTrigger,
    DpadX,
    DpadY,
}

impl GamepadAxis {
    pub(crate) const fn path(self) -> &'static str {
        match self {
            Self::LeftStickX => "Gamepad/LeftStickX",
            Self::LeftStickY => "Gamepad/LeftStickY",
            Self::RightStickX => "Gamepad/RightStickX",
            Self::RightStickY => "Gamepad/RightStickY",
            Self::LeftTrigger => "Gamepad/LeftTrigger",
            Self::RightTrigger => "Gamepad/RightTrigger",
            Self::DpadX => "Gamepad/DpadX",
            Self::DpadY => "Gamepad/DpadY",
        }
    }
}

/// One gamepad's controls in the latest frame.
#[derive(Clone)]
pub struct GamepadDevice<'a> {
    input: &'a Input,
    device: InputDevice,
}

impl<'a> GamepadDevice<'a> {
    /// The gamepad `device` is, when its layout is or extends `Gamepad`.
    pub fn of(input: &'a Input, device: &InputDevice) -> Option<Self> {
        device.is(input, &InputLayouts::GAMEPAD).then(|| Self {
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
    pub fn started_this_frame(&self, button: GamepadButton) -> bool {
        self.edge(button, true)
    }

    /// Whether `button` went up this frame.
    pub fn canceled_this_frame(&self, button: GamepadButton) -> bool {
        self.edge(button, false)
    }

    /// Whether `button` is down.
    pub fn is_pressed(&self, button: GamepadButton) -> bool {
        self.value(&InputControlPath::of_gamepad_button(button)).button()
    }

    /// The axis's value: -1 to 1 for a stick or the d-pad, 0 to 1 for a
    /// trigger.
    pub fn axis(&self, axis: GamepadAxis) -> f32 {
        match self.value(&InputControlPath::of_gamepad_axis(axis)) {
            InputValue::Axis(value) => value,
            _ => 0.0,
        }
    }

    /// The stick's position, each axis -1 to 1.
    pub fn stick(&self, stick: GamepadStick) -> Vector2 {
        match self.value(&InputControlPath::of_gamepad_stick(stick)) {
            InputValue::Vector2(value) => value,
            _ => Vector2::ZERO,
        }
    }

    fn value(&self, path: &InputControlPath) -> InputValue {
        let state = &self.input.state;
        state.validated_control_value(state.device_path_value(self.device.id(), path.as_str()))
    }

    fn edge(&self, button: GamepadButton, started: bool) -> bool {
        InputControlPath::of_gamepad_button(button)
            .control(self.input)
            .is_some_and(|control| self.input.state.device_control_edge(self.device.id(), control, started))
    }
}
