use acacia_test::TestCommand;

use acacia_input::{
    injection::{controls, PendingInput},
    InputResource,
};

#[cfg(feature = "window")]
mod windows;
#[cfg(feature = "window")]
pub use windows::report_frame;

pub fn queue(
    world: &mut acacia_ecs::World,
    pending: &mut PendingInput,
    command: &TestCommand,
) -> Result<(), String> {
    #[cfg(feature = "window")]
    {
        windows::queue(world, pending, command)
    }
    #[cfg(not(feature = "window"))]
    {
        if window_id(command) != 0 {
            return Err("the test host has no window package".into());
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
) -> Result<(), String> {
    let input = world
        .get_resource::<InputResource>()
        .ok_or("the test host has no input state")?;
    match command {
        TestCommand::Press { key, .. } | TestCommand::Release { key, .. } => {
            controls::validate_key(key)?;
            pending.queue_key(key, matches!(command, TestCommand::Press { .. }));
        }
        TestCommand::TypeText { text, .. } => pending.queue_keyboard_text(text),
        TestCommand::MovePointer { x, y, .. } => {
            controls::validate_pointer(pending, Some(&input), [*x, *y])?;
            pending.queue_pointer([*x, *y]);
        }
        TestCommand::PressMouse { button, .. } | TestCommand::ReleaseMouse { button, .. } => {
            controls::validate_mouse_button(button)?;
            pending.queue_mouse_button(button, matches!(command, TestCommand::PressMouse { .. }));
        }
        TestCommand::Scroll { x, y, .. } => {
            controls::validate_finite([*x, *y], "scroll delta")?;
            controls::validate_finite(pending.scroll_after([*x, *y]), "accumulated scroll delta")?;
            pending.queue_scroll([*x, *y]);
        }
        TestCommand::SetGamepadButton {
            device,
            button,
            pressed,
        } => {
            validate_device(*device)?;
            let name = controls::GAMEPAD_BUTTONS
                .get(*button as usize)
                .ok_or_else(|| format!("unknown gamepad button {button}"))?;
            pending.queue_gamepad_button(*device, name, *pressed);
        }
        TestCommand::SetGamepadAxis {
            device,
            axis,
            value,
        } => {
            validate_device(*device)?;
            let name = controls::GAMEPAD_AXES
                .get(*axis as usize)
                .ok_or_else(|| format!("unknown gamepad axis {axis}"))?;
            let minimum = if matches!(*name, "LeftTrigger" | "RightTrigger") {
                0.0
            } else {
                -1.0
            };
            if !value.is_finite() || !(minimum..=1.0).contains(value) {
                return Err(format!(
                    "gamepad axis {name} must be finite and within {minimum}..=1"
                ));
            }
            pending.queue_gamepad_axis(*device, name, *value);
        }
        TestCommand::ReleaseAll => pending.release_all(),
        _ => return Err("command is not an input operation".into()),
    }
    Ok(())
}

fn validate_device(device: u32) -> Result<(), String> {
    if device >= u32::MAX - 1 {
        Err("gamepad device id is reserved for the keyboard or mouse".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/input.rs"]
mod tests;
