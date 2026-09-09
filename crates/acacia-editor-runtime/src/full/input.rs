use acacia_editor_play::{PlayError, PlayInputState};

use super::session::PlaySession;

#[cfg(feature = "editor-package-acacia-input")]
use acacia_input::{injection::controls, ControlId, InputResource};

#[cfg(feature = "editor-package-acacia-input")]
pub(super) use acacia_input::injection::PendingInput;

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn install_input_resource(app: &mut acacia_app::App) {
    app.world.insert_resource(InputResource::new());
    app.register_settings::<acacia_input::InputSettings>();
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn apply_pending_input(session: &mut PlaySession) {
    #[cfg(feature = "editor-package-acacia-window")]
    report_pointer_to_window(session);
    if let Some(input) = session.app.world.get_resource_mut::<InputResource>() {
        session.pending_input.apply_to(input);
    }
}

/// Report the agent's pointer the way a window backend reports a real one.
/// UI routing reads the window's pointer facts, so a play session that only
/// wrote the gameplay input state would point at nothing.
#[cfg(all(
    feature = "editor-package-acacia-input",
    feature = "editor-package-acacia-window"
))]
fn report_pointer_to_window(session: &mut PlaySession) {
    let report = session.pending_input.pointer_report();
    let Some(frames) = session
        .app
        .world
        .get_resource_mut::<acacia_window::WindowInputFrames>()
    else {
        return;
    };
    // A play frame starts here, so this frame's presses and releases are the
    // ones the pointer reports, never the previous frame's.
    frames.begin_frame();
    if let Some((position, buttons)) = report {
        frames.drive_pointer(acacia_window::PRIMARY_WINDOW_ID, position, &buttons);
    }
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn apply_pending_input(_session: &mut PlaySession) {}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn debug_state(session: &PlaySession) -> Result<PlayInputState, PlayError> {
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
    Ok(PlayInputState {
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
pub(super) fn debug_state(_session: &PlaySession) -> Result<PlayInputState, PlayError> {
    Err(PlayError::backend(
        "input state is not available in this editor build profile",
    ))
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn queue_keyboard_held(
    session: &mut PlaySession,
    keys: &[String],
) -> Result<(), PlayError> {
    for key in keys {
        controls::validate_key(key).map_err(PlayError::backend)?;
    }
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
    controls::validate_pointer(
        &session.pending_input,
        session.app.world.get_resource::<InputResource>().as_deref(),
        [x, y],
    )
    .map_err(PlayError::backend)?;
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
    controls::validate_mouse_button(button).map_err(PlayError::backend)
}

#[cfg(all(test, feature = "editor-package-acacia-input"))]
#[path = "../tests/full/input/mod.rs"]
mod tests;
