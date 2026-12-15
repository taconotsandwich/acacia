use std::fmt;

use acacia_test::{TestCommand, TestWindow};

use acacia_input::{
    InputResource,
    injection::{PendingInput, controls},
};

#[cfg(feature = "window")]
mod windows;
#[cfg(feature = "window")]
pub use windows::report_frame;

#[derive(Clone, Debug, PartialEq)]
pub enum TestInputError {
    NoWindowPackage {
        window: u64,
    },
    NoInputState,
    WindowNotOpen {
        window: u64,
    },
    AmbiguousWindow {
        selector: TestWindow,
    },
    WindowOpenMismatch {
        selector: TestWindow,
        expected: bool,
        actual: bool,
    },
    WindowSelectorNotOpen {
        selector: TestWindow,
    },
    NonPositiveWindowDimensions {
        width: u32,
        height: u32,
    },
    InvalidControl(String),
    UnknownGamepadButton {
        button: u32,
    },
    UnknownGamepadAxis {
        axis: u32,
    },
    NotAnInputCommand,
}

impl fmt::Display for TestInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWindowPackage { .. } => f.write_str("the test host has no window package"),
            Self::NoInputState => f.write_str("the test host has no input state"),
            Self::WindowNotOpen { window } => write!(f, "test window {window} is not open"),
            Self::AmbiguousWindow { selector } => write!(f, "test window {selector:?} is ambiguous; use a window id"),
            Self::WindowOpenMismatch {
                selector,
                expected,
                actual,
            } => write!(
                f,
                "test window {selector:?}: expected open={expected}, actual open={actual}"
            ),
            Self::WindowSelectorNotOpen { selector } => write!(f, "test window {selector:?} is not open"),
            Self::NonPositiveWindowDimensions { .. } => f.write_str("test window dimensions must be positive"),
            Self::InvalidControl(message) => f.write_str(message),
            Self::UnknownGamepadButton { button } => write!(f, "unknown gamepad button {button}"),
            Self::UnknownGamepadAxis { axis } => write!(f, "unknown gamepad axis {axis}"),
            Self::NotAnInputCommand => f.write_str("command is not an input operation"),
        }
    }
}

impl std::error::Error for TestInputError {}

pub fn queue(
    world: &mut acacia_ecs::World,
    pending: &mut PendingInput,
    command: &TestCommand,
) -> Result<(), TestInputError> {
    #[cfg(feature = "window")]
    {
        windows::queue(world, pending, command)
    }
    #[cfg(not(feature = "window"))]
    {
        let window = window_id(command);
        if window != 0 {
            return Err(TestInputError::NoWindowPackage { window });
        }
        queue_pending(world, pending, command)
    }
}

fn window_id(command: &TestCommand) -> u64 {
    match command {
        TestCommand::Press { window, .. }
        | TestCommand::Release { window, .. }
        | TestCommand::TypeText { window, .. }
        | TestCommand::MovePointer { window, .. }
        | TestCommand::PressMouse { window, .. }
        | TestCommand::ReleaseMouse { window, .. }
        | TestCommand::Scroll { window, .. } => *window,
        _ => 0,
    }
}

fn queue_pending(
    world: &acacia_ecs::World,
    pending: &mut PendingInput,
    command: &TestCommand,
) -> Result<(), TestInputError> {
    let input = world
        .get_resource::<InputResource>()
        .ok_or(TestInputError::NoInputState)?;
    match command {
        TestCommand::Press { key, .. } | TestCommand::Release { key, .. } => {
            controls::validate_key(key).map_err(|error| TestInputError::InvalidControl(error.to_string()))?;
            pending.queue_key(key, matches!(command, TestCommand::Press { .. }));
        }
        TestCommand::TypeText { text, .. } => pending.queue_keyboard_text(text),
        TestCommand::MovePointer { x, y, .. } => {
            controls::validate_pointer(pending, Some(&input), [*x, *y])
                .map_err(|error| TestInputError::InvalidControl(error.to_string()))?;
            pending.queue_pointer([*x, *y]);
        }
        TestCommand::PressMouse { button, .. } | TestCommand::ReleaseMouse { button, .. } => {
            controls::validate_mouse_button(button)
                .map_err(|error| TestInputError::InvalidControl(error.to_string()))?;
            pending.queue_mouse_button(button, matches!(command, TestCommand::PressMouse { .. }));
        }
        TestCommand::Scroll { x, y, .. } => {
            controls::validate_scroll(pending, [*x, *y])
                .map_err(|error| TestInputError::InvalidControl(error.to_string()))?;
            pending.queue_scroll([*x, *y]);
        }
        TestCommand::SetGamepadButton {
            device,
            button,
            pressed,
        } => {
            controls::validate_gamepad_device(*device)
                .map_err(|error| TestInputError::InvalidControl(error.to_string()))?;
            let name = controls::GAMEPAD_BUTTONS
                .get(*button as usize)
                .ok_or(TestInputError::UnknownGamepadButton { button: *button })?;
            pending.queue_gamepad_button(*device, name, *pressed);
        }
        TestCommand::SetGamepadAxis { device, axis, value } => {
            controls::validate_gamepad_device(*device)
                .map_err(|error| TestInputError::InvalidControl(error.to_string()))?;
            let name = controls::GAMEPAD_AXES
                .get(*axis as usize)
                .ok_or(TestInputError::UnknownGamepadAxis { axis: *axis })?;
            controls::validate_gamepad_axis(name, *value)
                .map_err(|error| TestInputError::InvalidControl(error.to_string()))?;
            pending.queue_gamepad_axis(*device, name, *value);
        }
        TestCommand::ReleaseAll => pending.release_all(),
        _ => return Err(TestInputError::NotAnInputCommand),
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/input.rs"]
mod tests;
