use super::PendingInput;
use crate::InputResource;

pub const KEYS: &[&str] = &[
    "Space",
    "Enter",
    "Escape",
    "Tab",
    "Backspace",
    "LeftShift",
    "RightShift",
    "LeftCtrl",
    "RightCtrl",
    "LeftAlt",
    "RightAlt",
    "LeftSuper",
    "RightSuper",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "A",
    "B",
    "C",
    "D",
    "E",
    "F",
    "G",
    "H",
    "I",
    "J",
    "K",
    "L",
    "M",
    "N",
    "O",
    "P",
    "Q",
    "R",
    "S",
    "T",
    "U",
    "V",
    "W",
    "X",
    "Y",
    "Z",
    "Alpha0",
    "Alpha1",
    "Alpha2",
    "Alpha3",
    "Alpha4",
    "Alpha5",
    "Alpha6",
    "Alpha7",
    "Alpha8",
    "Alpha9",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "Delete",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Insert",
    "CapsLock",
    "Comma",
    "Period",
    "Slash",
    "Semicolon",
    "Quote",
    "LeftBracket",
    "RightBracket",
    "Backslash",
    "Minus",
    "Equals",
    "BackQuote",
];

// Numeric command values follow the existing managed GamepadButton/GamepadAxis enums.
pub const GAMEPAD_BUTTONS: &[&str] = &[
    "South",
    "East",
    "North",
    "West",
    "LeftBumper",
    "RightBumper",
    "Select",
    "Start",
    "LeftStickPress",
    "RightStickPress",
    "DpadUp",
    "DpadDown",
    "DpadLeft",
    "DpadRight",
    "Guide",
];
pub const GAMEPAD_AXES: &[&str] = &[
    "LeftStickX",
    "LeftStickY",
    "RightStickX",
    "RightStickY",
    "LeftTrigger",
    "RightTrigger",
    "DpadX",
    "DpadY",
];

pub fn validate_key(key: &str) -> Result<(), String> {
    if KEYS.contains(&key) {
        Ok(())
    } else {
        Err(format!("unknown keyboard control '{key}'"))
    }
}

/// The id a pad takes in the injection queue: the two highest belong to the
/// keyboard and the mouse.
pub fn validate_gamepad_device(device: u32) -> Result<(), String> {
    if device >= u32::MAX - 1 {
        Err("gamepad device id is reserved for the keyboard or mouse".into())
    } else {
        Ok(())
    }
}

pub fn validate_gamepad_button(button: &str) -> Result<(), String> {
    if GAMEPAD_BUTTONS.contains(&button) {
        Ok(())
    } else {
        Err(format!("unknown gamepad button '{button}'"))
    }
}

/// A stick or d-pad axis reads -1 to 1, a trigger 0 to 1.
pub fn validate_gamepad_axis(axis: &str, value: f32) -> Result<(), String> {
    if !GAMEPAD_AXES.contains(&axis) {
        return Err(format!("unknown gamepad axis '{axis}'"));
    }
    let minimum = if matches!(axis, "LeftTrigger" | "RightTrigger") {
        0.0
    } else {
        -1.0
    };
    if value.is_finite() && (minimum..=1.0).contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "gamepad axis {axis} must be finite and within {minimum}..=1"
        ))
    }
}

pub fn validate_finite(values: [f32; 2], label: &str) -> Result<(), String> {
    if values.iter().all(|value| value.is_finite()) {
        Ok(())
    } else {
        Err(format!("{label} must contain finite coordinates"))
    }
}

/// A wheel movement `pending` can take: finite, and still finite once added
/// to what this frame already scrolled.
pub fn validate_scroll(pending: &PendingInput, delta: [f32; 2]) -> Result<(), String> {
    validate_finite(delta, "scroll delta")?;
    validate_finite(pending.scroll_after(delta), "accumulated scroll delta")
}

pub fn validate_pointer(
    pending: &PendingInput,
    input: Option<&InputResource>,
    position: [f32; 2],
) -> Result<(), String> {
    validate_finite(position, "pointer position")?;
    if let Some(previous) = pending.pointer_position() {
        validate_finite(
            [position[0] - previous[0], position[1] - previous[1]],
            "pointer movement",
        )?;
    }
    if let Some(input) = input {
        let previous = input.raw_state.mouse.position;
        validate_finite(
            [position[0] - previous[0], position[1] - previous[1]],
            "pointer delta",
        )?;
    }
    Ok(())
}

pub fn validate_mouse_button(button: &str) -> Result<(), String> {
    match button {
        "LeftButton" | "RightButton" | "MiddleButton" | "Button4" | "Button5" => Ok(()),
        other => Err(format!("unknown mouse button '{other}'; expected LeftButton, RightButton, MiddleButton, Button4, or Button5")),
    }
}

#[cfg(test)]
#[path = "../tests/input_controls.rs"]
mod tests;
