/// The name a built game reads a pointer button by, under `Mouse/`.
fn play_button_name(button: &str) -> Option<&'static str> {
    match button {
        "left" => Some("LeftButton"),
        "right" => Some("RightButton"),
        "middle" => Some("MiddleButton"),
        "back" => Some("Button4"),
        "forward" => Some("Button5"),
        _ => None,
    }
}

pub(super) fn update_play_buttons(
    buttons: &mut Vec<String>,
    button: &str,
    kind: &str,
) -> Vec<String> {
    if let Some(name) = play_button_name(button) {
        if kind == "down" {
            if !buttons.iter().any(|held| held == name) {
                buttons.push(name.to_string());
            }
        } else {
            buttons.retain(|held| held != name);
        }
    }
    buttons.clone()
}

pub(super) fn play_key_name(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        if text == " " {
            return Some("Space".to_string());
        }
        return None;
    }
    if trimmed.len() == 1 {
        let ch = trimmed.chars().next()?;
        if ch.is_ascii_alphabetic() {
            return Some(ch.to_ascii_uppercase().to_string());
        }
        if ch.is_ascii_digit() {
            return Some(format!("Alpha{ch}"));
        }
    }
    play_named_key(trimmed)
        .map(str::to_string)
        .or_else(|| play_text_input(text).is_none().then(|| trimmed.to_string()))
}

fn play_named_key(trimmed: &str) -> Option<&'static str> {
    match trimmed {
        "Return" | "Enter" => Some("Enter"),
        "Escape" | "Esc" => Some("Escape"),
        "Tab" => Some("Tab"),
        "Backspace" => Some("Backspace"),
        "Left" | "ArrowLeft" => Some("ArrowLeft"),
        "Right" | "ArrowRight" => Some("ArrowRight"),
        "Up" | "ArrowUp" => Some("ArrowUp"),
        "Down" | "ArrowDown" => Some("ArrowDown"),
        "Shift" | "LeftShift" => Some("LeftShift"),
        "RightShift" => Some("RightShift"),
        "Control" | "Ctrl" | "LeftControl" | "LeftCtrl" => Some("LeftCtrl"),
        "RightControl" | "RightCtrl" => Some("RightCtrl"),
        "Alt" | "Option" | "LeftAlt" => Some("LeftAlt"),
        "RightAlt" => Some("RightAlt"),
        "Meta" | "Command" | "Super" | "LeftSuper" => Some("LeftSuper"),
        _ => None,
    }
}

pub(super) fn play_text_input(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let trimmed = text.trim();
    if !trimmed.is_empty() && play_named_key(trimmed).is_some() {
        return None;
    }
    if text.chars().any(char::is_control) {
        return None;
    }
    Some(text.to_string())
}
