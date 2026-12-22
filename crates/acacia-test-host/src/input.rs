use acacia_test::{TestCommand, TestWindow};

use acacia_input::{
    Input,
    engine::InputState,
    injection::{PendingInput, controls},
};

#[cfg(feature = "window")]
mod windows;
#[cfg(feature = "window")]
pub use windows::report_frame;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum TestInputError {
    #[error("the test host has no window package")]
    NoWindowPackage { window: u64 },
    #[error("the test host has no input state")]
    NoInputState,
    #[error("test window {window} is not open")]
    WindowNotOpen { window: u64 },
    #[error("test window {selector:?} is ambiguous; use a window id")]
    AmbiguousWindow { selector: TestWindow },
    #[error("test window {selector:?}: expected open={expected}, actual open={actual}")]
    WindowOpenMismatch {
        selector: TestWindow,
        expected: bool,
        actual: bool,
    },
    #[error("test window {selector:?} is not open")]
    WindowSelectorNotOpen { selector: TestWindow },
    #[error("test window dimensions must be positive")]
    NonPositiveWindowDimensions { width: u32, height: u32 },
    #[error("{0}")]
    InvalidControl(#[from] controls::InputControlValidationError),
    #[error("unknown gamepad button {button}")]
    UnknownGamepadButton { button: u32 },
    #[error("unknown gamepad axis {axis}")]
    UnknownGamepadAxis { axis: u32 },
    #[error("command is not an input operation")]
    NotAnInputCommand,
}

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
    let input = world.get_resource::<Input>().ok_or(TestInputError::NoInputState)?;
    let state = InputState::of(&input);
    match command {
        TestCommand::Press { key, .. } | TestCommand::Release { key, .. } => {
            controls::validate_key(key)?;
            pending.queue_key(key, matches!(command, TestCommand::Press { .. }));
        }
        TestCommand::TypeText { text, .. } => pending.queue_keyboard_text(text),
        TestCommand::MovePointer { x, y, .. } => {
            controls::validate_pointer(pending, Some(state), [*x, *y])?;
            pending.queue_pointer([*x, *y]);
        }
        TestCommand::PressMouse { button, .. } | TestCommand::ReleaseMouse { button, .. } => {
            controls::validate_mouse_button(button)?;
            pending.queue_mouse_button(button, matches!(command, TestCommand::PressMouse { .. }));
        }
        TestCommand::Scroll { x, y, .. } => {
            controls::validate_scroll(pending, [*x, *y])?;
            pending.queue_scroll([*x, *y]);
        }
        TestCommand::SetGamepadButton {
            device,
            button,
            pressed,
        } => {
            controls::validate_gamepad_device(*device)?;
            let name = controls::GAMEPAD_BUTTONS
                .get(*button as usize)
                .ok_or(TestInputError::UnknownGamepadButton { button: *button })?;
            pending.queue_gamepad_button(*device, name, *pressed);
        }
        TestCommand::SetGamepadAxis { device, axis, value } => {
            controls::validate_gamepad_device(*device)?;
            let name = controls::GAMEPAD_AXES
                .get(*axis as usize)
                .ok_or(TestInputError::UnknownGamepadAxis { axis: *axis })?;
            controls::validate_gamepad_axis(name, *value)?;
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
