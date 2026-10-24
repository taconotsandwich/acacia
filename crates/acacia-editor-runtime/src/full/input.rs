use acacia_editor_play::{PlayError, PlayInputState};

#[cfg(feature = "editor-package-acacia-input")]
mod debugger;

use super::session::PlaySession;

#[cfg(all(feature = "project-tests", feature = "editor-package-acacia-input"))]
pub(super) fn queue_test_input(
    session: &mut PlaySession,
    command: &acacia_test::TestCommand,
) -> Result<(), PlayError> {
    acacia_test_host::input::queue(&mut session.app.world, &mut session.pending_input, command)
        .map_err(PlayError::backend)
}

#[cfg(all(
    feature = "project-tests",
    not(feature = "editor-package-acacia-input")
))]
pub(super) fn queue_test_input(
    _session: &mut PlaySession,
    _command: &acacia_test::TestCommand,
) -> Result<(), PlayError> {
    Err(PlayError::backend("this test host has no input package"))
}

#[cfg(feature = "editor-package-acacia-input")]
use acacia_input::{ControlId, InputResource};

#[cfg(feature = "editor-package-acacia-input")]
pub(super) use acacia_input::injection::PendingInput;
#[cfg(feature = "editor-package-acacia-input")]
use acacia_input::injection::{controls, InputQueue};

pub(super) fn set_key_labels(
    session: &mut PlaySession,
    labels: Vec<(String, String)>,
) -> Result<(), PlayError> {
    #[cfg(feature = "editor-package-acacia-input")]
    {
        for (key, _) in &labels {
            controls::validate_key(key).map_err(PlayError::backend)?;
        }
        if let Some(queue) = session.app.world.get_resource::<InputQueue>() {
            queue.set_key_labels(labels);
        }
    }
    #[cfg(not(feature = "editor-package-acacia-input"))]
    let _ = (session, labels);
    Ok(())
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn install_input_resource(app: &mut acacia_app::App) {
    if app.world.get_resource::<InputQueue>().is_some() {
        return;
    }
    if app.world.get_resource::<InputResource>().is_none() {
        app.add_plugin(acacia_input::InputPlugin);
    }
    let queue = InputQueue::install(app.world.resource_mut::<InputResource>());
    app.world.insert_resource(queue);
    app.add_plugin(acacia_input::InputPlugin);
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn apply_pending_input(session: &mut PlaySession) -> Result<(), PlayError> {
    let queue = session
        .app
        .world
        .get_resource::<InputQueue>()
        .map(|queue| queue.clone());
    if let Some(input) = session.app.world.get_resource::<InputResource>() {
        let queue =
            queue.ok_or_else(|| PlayError::backend("play input provider is not installed"))?;
        session.pending_input.apply_to(&input, &queue);
    }
    #[cfg(feature = "editor-package-acacia-window")]
    report_input_to_window(session);
    session.pending_input.finish_frame();
    Ok(())
}

/// Feed the window's own events, then queued input, through the same window
/// facts used by UI routing.
#[cfg(all(
    feature = "editor-package-acacia-input",
    feature = "editor-package-acacia-window"
))]
fn report_input_to_window(session: &mut PlaySession) {
    #[cfg(feature = "project-tests")]
    acacia_test_host::input::report_frame(&mut session.app.world, &session.pending_input);
    #[cfg(not(feature = "project-tests"))]
    {
        let world = &mut session.app.world;
        let window_events = world
            .get_resource_mut::<acacia_window::WindowEvents>()
            .map(|events| std::mem::take(&mut events.queue))
            .unwrap_or_default();
        if let Some(frames) = world.get_resource_mut::<acacia_window::WindowInputFrames>() {
            frames.begin_frame();
            for event in window_events
                .into_iter()
                .chain(acacia_window::injection::window_events(
                    acacia_window::PRIMARY_WINDOW_ID,
                    session.pending_input.events(),
                ))
            {
                frames.ingest(&event);
            }
        }
    }
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn apply_pending_input(_session: &mut PlaySession) -> Result<(), PlayError> {
    Ok(())
}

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
    let handlers =
        acacia_runtime::managed_input_handlers(&session.app.world).map_err(PlayError::backend)?;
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
        ..debugger::state(&input, &handlers)
    })
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn debug_state(_session: &PlaySession) -> Result<PlayInputState, PlayError> {
    Err(PlayError::backend(
        "input state is not available in this editor build profile",
    ))
}

/// Hold exactly the known keys of `keys`. A name the game has no key for
/// keeps none of the others from it, as a built game reads the keys it knows
/// whatever else the keyboard holds; the error names the unknown ones.
#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn queue_keyboard_held(
    session: &mut PlaySession,
    keys: &[String],
) -> Result<(), PlayError> {
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    let mut known = Vec::with_capacity(keys.len());
    let mut unknown = Vec::new();
    for key in keys {
        match controls::validate_key(key) {
            Ok(()) => known.push(key.clone()),
            Err(error) => unknown.push(error),
        }
    }
    session.pending_input.queue_keyboard_held(&known);
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(PlayError::backend(unknown.join("; ")))
    }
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

/// Queue one step of a composition. A preedit's selection is a byte range on
/// character boundaries inside its text, as a platform reports one.
#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn queue_composition(
    session: &mut PlaySession,
    step: &acacia_editor_play::PlayComposition,
) -> Result<(), PlayError> {
    use acacia_editor_play::PlayComposition;
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept text input)",
    )?;
    match step {
        PlayComposition::Started => session.pending_input.queue_composition_started(),
        PlayComposition::Updated { text, selection } => {
            if let Some((start, end)) = *selection {
                if start > end || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
                    return Err(PlayError::backend(format!(
                        "composition selection {start}..{end} is not a range of {text:?}"
                    )));
                }
            }
            session
                .pending_input
                .queue_composition_updated(text, *selection);
        }
        PlayComposition::Ended => session.pending_input.queue_composition_ended(),
    }
    Ok(())
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn queue_composition(
    _session: &mut PlaySession,
    _step: &acacia_editor_play::PlayComposition,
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
pub(super) fn queue_scroll(session: &mut PlaySession, delta: [f32; 2]) -> Result<(), PlayError> {
    controls::validate_scroll(&session.pending_input, delta).map_err(PlayError::backend)?;
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    session.pending_input.queue_scroll(delta);
    Ok(())
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn queue_scroll(_session: &mut PlaySession, _delta: [f32; 2]) -> Result<(), PlayError> {
    Err(PlayError::backend(
        "scroll injection is not available in this editor build profile",
    ))
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn queue_mouse_motion(
    session: &mut PlaySession,
    delta: [f32; 2],
) -> Result<(), PlayError> {
    controls::validate_motion(&session.pending_input, delta).map_err(PlayError::backend)?;
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    session.pending_input.queue_mouse_motion(delta);
    Ok(())
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn queue_mouse_motion(
    _session: &mut PlaySession,
    _delta: [f32; 2],
) -> Result<(), PlayError> {
    Err(PlayError::backend(
        "mouse motion injection is not available in this editor build profile",
    ))
}

#[cfg(feature = "editor-package-acacia-input")]
pub(super) fn queue_gamepad(
    session: &mut PlaySession,
    pad: u32,
    control: &str,
    value: acacia_editor_play::PlayGamepadValue,
) -> Result<(), PlayError> {
    use acacia_editor_play::PlayGamepadValue;
    controls::validate_gamepad_device(pad).map_err(PlayError::backend)?;
    match value {
        PlayGamepadValue::Button(_) => controls::validate_gamepad_button(control),
        PlayGamepadValue::Axis(value) => controls::validate_gamepad_axis(control, value),
    }
    .map_err(PlayError::backend)?;
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    match value {
        PlayGamepadValue::Button(pressed) => session
            .pending_input
            .queue_gamepad_button(pad, control, pressed),
        PlayGamepadValue::Axis(value) => session
            .pending_input
            .queue_gamepad_axis(pad, control, value),
    }
    Ok(())
}

#[cfg(not(feature = "editor-package-acacia-input"))]
pub(super) fn queue_gamepad(
    _session: &mut PlaySession,
    _pad: u32,
    _control: &str,
    _value: acacia_editor_play::PlayGamepadValue,
) -> Result<(), PlayError> {
    Err(PlayError::backend(
        "gamepad injection is not available in this editor build profile",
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
