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
