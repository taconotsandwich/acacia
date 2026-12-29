//! Play input: what the editor sends a session's game reaches it through the
//! production input provider, one frame at a time.

use acacia_app::App;
use acacia_ecs::World;
use acacia_editor_play::{PlayError, PlayInput, PlayInputState};
use acacia_input::cursor::{CursorIcon, CursorRequest};
use acacia_input::injection::{InputQueue, PendingInput, controls};
use acacia_input::{ControlId, Input as InputRes, engine::InputState};

use acacia_editor_runtime::session::PlaySession;
use acacia_editor_runtime::session_extension::PlaySessionExtension;

mod debugger;

/// The input package's part in every play session: the input it queues waits
/// in the session's [`PendingInput`] until the next frame.
struct Input;

const INPUT: &'static dyn PlaySessionExtension = &Input;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(INPUT);
}

impl PlaySessionExtension for Input {
    fn install(&self, app: &mut App, scripts: bool) {
        if scripts || app.world.get_resource::<InputRes>().is_some() {
            install_input_resource(app);
        }
    }

    fn before_frame(&self, session: &mut PlaySession) -> Result<(), PlayError> {
        apply_pending_input(session)
    }

    fn send_input(&self, session: &mut PlaySession, input: &PlayInput) -> Option<Result<(), PlayError>> {
        Some(match input {
            PlayInput::KeyLabels(labels) => set_key_labels(session, labels.clone()),
            PlayInput::Keys(keys) => queue_keyboard_held(session, keys),
            PlayInput::Text(text) => queue_keyboard_text(session, text),
            PlayInput::KeyText { key, text } => (|| {
                controls::validate_key(key).map_err(|error| PlayError::backend(error.to_string()))?;
                ensure_input_resource(session, "this play session has no input state")?;
                session.domain_mut::<PendingInput>().queue_key_text(key, text);
                Ok(())
            })(),
            PlayInput::Pointer { x, y, buttons } => queue_pointer_held(session, *x, *y, buttons),
            PlayInput::Scroll { x, y } => queue_scroll(session, [*x, *y]),
            PlayInput::MouseMotion { x, y } => queue_mouse_motion(session, [*x, *y]),
            PlayInput::Composition(step) => queue_composition(session, step),
            #[cfg(not(feature = "gamepad"))]
            PlayInput::Gamepad { .. } => Ok(()),
            #[cfg(feature = "gamepad")]
            PlayInput::Gamepad { pad, control, value } => queue_gamepad(session, *pad, control, *value),
            PlayInput::FreeCursor => {
                show_script_cursor(session);
                Ok(())
            }
        })
    }

    fn before_script_reload(&self, session: &mut PlaySession) {
        if let Some(mut input) = session.world_mut().get_resource_mut::<InputRes>()
            && InputState::of(&input).script_cursor_request(GAME_WINDOW).is_some()
        {
            InputState::of_mut(&mut input).set_script_cursor_request(GAME_WINDOW, None);
        }
        if session
            .world()
            .get_resource::<acacia_input::CursorState>()
            .is_some_and(|cursor| !cursor.texture.is_nil() || cursor.is_picture_pending())
        {
            session
                .world_mut()
                .resource_mut::<acacia_input::CursorState>()
                .withdraw_picture(GAME_WINDOW);
        }
    }

    fn input_state(&self, session: &PlaySession) -> Option<Result<PlayInputState, PlayError>> {
        Some(debug_state(session))
    }

    #[cfg(feature = "project-tests")]
    fn queue_test_input(
        &self,
        session: &mut PlaySession,
        command: &acacia_test::TestCommand,
    ) -> Option<Result<(), PlayError>> {
        #[cfg(not(feature = "gamepad"))]
        if matches!(
            command,
            acacia_test::TestCommand::SetGamepadButton { .. } | acacia_test::TestCommand::SetGamepadAxis { .. }
        ) {
            return Some(Ok(()));
        }
        let (world, pending) = session.world_and_domain::<PendingInput>();
        Some(
            acacia_test_host::input::queue(world, pending, command)
                .map_err(|error| PlayError::backend(error.to_string())),
        )
    }
}

/// The window whose pointer a session's scripts shape.
const GAME_WINDOW: u64 = acacia_window::PRIMARY_WINDOW_ID.0;

/// Drop a script's request that hides the pointer. It stands until it is
/// dropped, so the input system would hide the freed cursor again. Any other
/// shape or picture is kept: a freed cursor shows in the shape it had.
fn show_script_cursor(session: &mut PlaySession) {
    let Some(mut input) = session.world_mut().get_resource_mut::<InputRes>() else {
        return;
    };
    let hidden = Some(&CursorRequest::Icon(CursorIcon::Hidden));
    if InputState::of(&input).script_cursor_request(GAME_WINDOW) == hidden {
        InputState::of_mut(&mut input).set_script_cursor_request(GAME_WINDOW, None);
    }
}

pub(crate) fn set_key_labels(session: &mut PlaySession, labels: Vec<(String, String)>) -> Result<(), PlayError> {
    {
        for (key, _) in &labels {
            controls::validate_key(key).map_err(|error| PlayError::backend(error.to_string()))?;
        }
        if let Some(queue) = session.world().get_resource::<InputQueue>() {
            queue.set_key_labels(labels);
        }
    }

    Ok(())
}

pub(crate) fn install_input_resource(app: &mut acacia_app::App) {
    if app.world.get_resource::<InputQueue>().is_some() {
        return;
    }
    if app.world.get_resource::<InputRes>().is_none() {
        app.add_plugin(acacia_input::InputPlugin);
    }
    let queue = InputQueue::install(InputState::of_mut(&mut app.world.resource_mut::<InputRes>()));
    app.world.insert_resource(queue);
    app.add_plugin(acacia_input::InputPlugin);
}

pub(crate) fn apply_pending_input(session: &mut PlaySession) -> Result<(), PlayError> {
    let (world, pending) = session.world_and_domain::<PendingInput>();
    let queue = world.get_resource::<InputQueue>().map(|queue| queue.clone());
    if let Some(input) = world.get_resource::<InputRes>() {
        let queue = queue.ok_or_else(|| PlayError::backend("play input provider is not installed"))?;
        pending.apply_to(InputState::of(&input), &queue);
    }
    report_input_to_window(world, pending);
    pending.finish_frame();
    Ok(())
}

/// Feed the window's own events, then queued input, through the same window
/// facts used by UI routing.
fn report_input_to_window(world: &mut World, pending: &PendingInput) {
    #[cfg(feature = "project-tests")]
    acacia_test_host::input::report_frame(world, pending);
    #[cfg(not(feature = "project-tests"))]
    acacia_window::engine::advance_window_input_frames(
        world,
        acacia_window::injection::window_events(acacia_window::PRIMARY_WINDOW_ID, pending.events()),
    );
}

pub(crate) fn debug_state(session: &PlaySession) -> Result<PlayInputState, PlayError> {
    let input = session.world().get_resource::<InputRes>().ok_or_else(|| {
        PlayError::backend("this play session has no input state (only scripted sessions expose input)")
    })?;
    let input = InputState::of(&input);
    let state = debugger::state(input);
    #[cfg(feature = "input-maps")]
    let state = {
        let handlers = acacia_runtime::managed_input_handlers(session.world())
            .map_err(|error| PlayError::backend(error.to_string()))?;
        debugger::with_actions(state, input, &handlers)
    };
    let keyboard_down = sorted_control_names(input.raw_state.keyboard.down_this_frame.iter(), &input.interner);
    let keyboard_held = sorted_control_names(input.raw_state.keyboard.held.iter(), &input.interner);
    let keyboard_up = sorted_control_names(input.raw_state.keyboard.up_this_frame.iter(), &input.interner);
    let mouse_down = sorted_control_names(input.raw_state.mouse.down_this_frame.iter(), &input.interner);
    let mouse_held = sorted_control_names(input.raw_state.mouse.held.iter(), &input.interner);
    let mouse_up = sorted_control_names(input.raw_state.mouse.up_this_frame.iter(), &input.interner);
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
        pending_events: session
            .domain::<PendingInput>()
            .map_or(0, PendingInput::pending_event_count),
        ..state
    })
}

/// Hold exactly the known keys of `keys`. A name the game has no key for
/// keeps none of the others from it, as a built game reads the keys it knows
/// whatever else the keyboard holds; the error names the unknown ones.
pub(crate) fn queue_keyboard_held(session: &mut PlaySession, keys: &[String]) -> Result<(), PlayError> {
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    let mut known = Vec::with_capacity(keys.len());
    let mut unknown = Vec::new();
    for key in keys {
        match controls::validate_key(key) {
            Ok(()) => known.push(key.clone()),
            Err(error) => unknown.push(error.to_string()),
        }
    }
    session.domain_mut::<PendingInput>().queue_keyboard_held(&known);
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(PlayError::backend(unknown.join("; ")))
    }
}

pub(crate) fn queue_keyboard_text(session: &mut PlaySession, text: &str) -> Result<(), PlayError> {
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept text input)",
    )?;
    session.domain_mut::<PendingInput>().queue_keyboard_text(text);
    Ok(())
}

/// Queue one step of a composition. A preedit's selection is a byte range on
/// character boundaries inside its text, as a platform reports one.
pub(crate) fn queue_composition(
    session: &mut PlaySession,
    step: &acacia_editor_play::PlayComposition,
) -> Result<(), PlayError> {
    use acacia_editor_play::PlayComposition;
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept text input)",
    )?;
    let pending = session.domain_mut::<PendingInput>();
    match step {
        PlayComposition::Started => pending.queue_composition_started(),
        PlayComposition::Updated { text, selection } => {
            if let Some((start, end)) = *selection
                && (start > end || !text.is_char_boundary(start) || !text.is_char_boundary(end))
            {
                return Err(PlayError::backend(format!(
                    "composition selection {start}..{end} is not a range of {text:?}"
                )));
            }
            pending.queue_composition_updated(text, *selection);
        }
        PlayComposition::Ended => pending.queue_composition_ended(),
    }
    Ok(())
}

pub(crate) fn queue_pointer_held(
    session: &mut PlaySession,
    x: f32,
    y: f32,
    buttons: &[String],
) -> Result<(), PlayError> {
    {
        let (world, pending) = session.world_and_domain::<PendingInput>();
        let input = world.get_resource::<InputRes>();
        controls::validate_pointer(pending, input.as_deref().map(InputState::of), [x, y])
            .map_err(|error| PlayError::backend(error.to_string()))?;
    }
    for button in buttons {
        canonical_mouse_button_name(button)?;
    }
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    session.domain_mut::<PendingInput>().queue_pointer_held([x, y], buttons);
    Ok(())
}

pub(crate) fn queue_scroll(session: &mut PlaySession, delta: [f32; 2]) -> Result<(), PlayError> {
    controls::validate_scroll(session.domain_mut::<PendingInput>(), delta)
        .map_err(|error| PlayError::backend(error.to_string()))?;
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    session.domain_mut::<PendingInput>().queue_scroll(delta);
    Ok(())
}

pub(crate) fn queue_mouse_motion(session: &mut PlaySession, delta: [f32; 2]) -> Result<(), PlayError> {
    controls::validate_motion(session.domain_mut::<PendingInput>(), delta)
        .map_err(|error| PlayError::backend(error.to_string()))?;
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    session.domain_mut::<PendingInput>().queue_mouse_motion(delta);
    Ok(())
}

#[cfg(feature = "gamepad")]
pub(crate) fn queue_gamepad(
    session: &mut PlaySession,
    pad: u32,
    control: &str,
    value: acacia_editor_play::PlayGamepadValue,
) -> Result<(), PlayError> {
    use acacia_editor_play::PlayGamepadValue;
    controls::validate_gamepad_device(pad).map_err(|error| PlayError::backend(error.to_string()))?;
    match value {
        PlayGamepadValue::Button(_) => controls::validate_gamepad_button(control),
        PlayGamepadValue::Axis(value) => controls::validate_gamepad_axis(control, value),
    }
    .map_err(|error| PlayError::backend(error.to_string()))?;
    ensure_input_resource(
        session,
        "this play session has no input state (only scripted sessions accept input)",
    )?;
    let pending = session.domain_mut::<PendingInput>();
    match value {
        PlayGamepadValue::Button(pressed) => pending.queue_gamepad_button(pad, control, pressed),
        PlayGamepadValue::Axis(value) => pending.queue_gamepad_axis(pad, control, value),
    }
    Ok(())
}

fn ensure_input_resource(session: &PlaySession, message: &str) -> Result<(), PlayError> {
    session
        .world()
        .get_resource::<InputRes>()
        .ok_or_else(|| PlayError::backend(message))
        .map(|_| ())
}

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

fn canonical_mouse_button_name(button: &str) -> Result<(), PlayError> {
    controls::validate_mouse_button(button).map_err(|error| PlayError::backend(error.to_string()))
}

#[cfg(test)]
#[path = "tests/play/mod.rs"]
mod tests;
