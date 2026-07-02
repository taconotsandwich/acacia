use acacia_editor::play::PlayError;

use super::session::PlaySession;

#[cfg(feature = "editor-package-acacia-input")]
use acacia_input::{ControlId, InputResource};

#[cfg(feature = "editor-package-acacia-input")]
mod pending;
#[cfg(feature = "editor-package-acacia-input")]
pub(super) use pending::PendingPlayInput;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuntimeInputDebugState {
    pub keyboard_down: Vec<String>,
    pub keyboard_held: Vec<String>,
    pub keyboard_up: Vec<String>,
    pub keyboard_text: String,
    pub mouse_down: Vec<String>,
    pub mouse_held: Vec<String>,
    pub mouse_up: Vec<String>,
    pub mouse_position: [f32; 2],
    pub mouse_delta: [f32; 2],
    pub pending_events: usize,
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn install_input_resource(app: &mut acacia_app::App) {
    app.world.insert_resource(InputResource::new());
    app.register_settings::<acacia_input::InputSettings>();
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn apply_pending_input(session: &mut PlaySession) {
    if let Some(input) = session.app.world.get_resource_mut::<InputResource>() {
        session.pending_input.apply_to(input);
    }
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn apply_pending_input(_session: &mut PlaySession) {}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn debug_state(session: &PlaySession) -> Result<RuntimeInputDebugState, PlayError> {
    let input = session
        .app
        .world
        .get_resource::<InputResource>()
        .ok_or_else(|| {
            PlayError::backend(
                "this play session has no input state (only scripted sessions expose input)",
            )
        })?;
    let keyboard_down = sorted_control_names(
        input.raw_state.keyboard.down_this_frame.iter(),
        &input.interner,
    );
    let keyboard_held = sorted_control_names(input.raw_state.keyboard.held.iter(), &input.interner);
    let keyboard_up = sorted_control_names(
        input.raw_state.keyboard.up_this_frame.iter(),
        &input.interner,
    );
    let mouse_down = sorted_control_names(
        input.raw_state.mouse.down_this_frame.iter(),
        &input.interner,
    );
    let mouse_held = sorted_control_names(input.raw_state.mouse.held.iter(), &input.interner);
    let mouse_up =
        sorted_control_names(input.raw_state.mouse.up_this_frame.iter(), &input.interner);
    Ok(RuntimeInputDebugState {
        keyboard_down,
        keyboard_held,
        keyboard_up,
        keyboard_text: input.raw_state.keyboard.text_this_frame().to_string(),
        mouse_down,
        mouse_held,
        mouse_up,
        mouse_position: input.raw_state.mouse.position,
        mouse_delta: input.raw_state.mouse.delta,
        pending_events: session.pending_input.pending_event_count(),
    })
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn debug_state(_session: &PlaySession) -> Result<RuntimeInputDebugState, PlayError> {
    Err(PlayError::backend(
        "input state is not available in this editor build profile",
    ))
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn queue_keyboard_held(
    session: &mut PlaySession,
    keys: &[String],
) -> Result<(), PlayError> {
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    session.pending_input.queue_keyboard_held(keys);
    Ok(())
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn queue_keyboard_held(
    _session: &mut PlaySession,
    _keys: &[String],
) -> Result<(), PlayError> {
    Err(PlayError::backend(
        "input injection is not available in this editor build profile",
    ))
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn queue_keyboard_text(session: &mut PlaySession, text: &str) -> Result<(), PlayError> {
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept text input)",
    )?;
    session.pending_input.queue_keyboard_text(text);
    Ok(())
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn queue_keyboard_text(
    _session: &mut PlaySession,
    _text: &str,
) -> Result<(), PlayError> {
    Err(PlayError::backend(
        "text input injection is not available in this editor build profile",
    ))
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn queue_pointer_held(
    session: &mut PlaySession,
    x: f32,
    y: f32,
    buttons: &[String],
) -> Result<(), PlayError> {
    for button in buttons {
        canonical_mouse_button_name(button)?;
    }
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    session.pending_input.queue_pointer_held([x, y], buttons);
    Ok(())
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn queue_pointer_held(
    _session: &mut PlaySession,
    _x: f32,
    _y: f32,
    _buttons: &[String],
) -> Result<(), PlayError> {
    Err(PlayError::backend(
        "pointer injection is not available in this editor build profile",
    ))
}

#[cfg(feature = "editor-package-acacia-input")]
fn ensure_input_resource(session: &PlaySession, message: &str) -> Result<(), PlayError> {
    session
        .app
        .world
        .get_resource::<InputResource>()
        .ok_or_else(|| PlayError::backend(message))
        .map(|_| ())
}

#[cfg(feature = "editor-package-acacia-input")]
fn sorted_control_names<'a>(
    controls: impl IntoIterator<Item = &'a ControlId>,
    interner: &acacia_input::ControlPathInterner,
) -> Vec<String> {
    let mut names = controls
        .into_iter()
        .filter_map(|id| interner.resolve(id.0).map(str::to_string))
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[cfg(feature = "editor-package-acacia-input")]
fn canonical_mouse_button_name(button: &str) -> Result<(), PlayError> {
    match button {
        "LeftButton" | "RightButton" | "MiddleButton" | "Button4" | "Button5" => Ok(()),
        other => Err(PlayError::backend(format!(
            "unknown mouse button '{other}'; expected LeftButton, RightButton, MiddleButton, Button4, or Button5"
        ))),
    }
}

#[cfg(all(test, feature = "editor-package-acacia-input"))]
mod tests {
    use super::*;

    #[test]
    fn mouse_button_validation_requires_canonical_names() {
        assert!(canonical_mouse_button_name("LeftButton").is_ok());
        assert!(canonical_mouse_button_name("RightButton").is_ok());
        assert!(canonical_mouse_button_name("leftButton").is_err());
        assert!(canonical_mouse_button_name("Left").is_err());
    }
}
