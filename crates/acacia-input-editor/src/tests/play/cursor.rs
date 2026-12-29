use acacia_input::cursor::CursorState;
use acacia_input::engine::{apply_set_cursor_icon, check_set_cursor_icon};
use acacia_window::{PointerCapabilities, WindowState};

use super::*;

/// Ask for `icon` as a script of the session does, and give the shape the
/// input system then resolves for the game's window.
fn ask(backend: &mut RuntimePlayBackend, icon: CursorIcon) -> CursorIcon {
    let world = backend.play_session_mut().unwrap().world_mut();
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .set_script_cursor_request(GAME_WINDOW, Some(CursorRequest::Icon(icon)));
    resolved(backend)
}

/// The shape the input system resolves for the game's window.
fn resolved(backend: &mut RuntimePlayBackend) -> CursorIcon {
    let world = backend.play_session_mut().unwrap().world_mut();
    let mut cursor = CursorState::new();
    InputState::of_mut(&mut world.resource_mut::<Input>()).resolve_window_cursors(&mut cursor, false);
    cursor
        .window_appearance(GAME_WINDOW)
        .expect("the game's window has a cursor")
        .icon
}

/// A cursor the editor frees shows: a script's `Hidden` does not come back by
/// itself, though it stands when the script asks for it again. Any other
/// shape is kept.
#[test]
fn freeing_the_cursor_drops_only_a_script_shape_that_hides_it() {
    let mut backend = input_backend();
    for (asked, freed) in [
        (CursorIcon::Hidden, CursorIcon::Default),
        (CursorIcon::Crosshair, CursorIcon::Crosshair),
        (CursorIcon::Hidden, CursorIcon::Default),
    ] {
        assert_eq!(ask(&mut backend, asked), asked);
        backend.send_input(PlayInput::FreeCursor).unwrap();
        assert_eq!(resolved(&mut backend), freed);
    }
    backend.exit().unwrap();
}

/// The shape the old scripts asked for does not outlive them.
#[test]
fn a_script_reload_drops_the_shape_a_script_asked_for() {
    let mut backend = input_backend();
    assert_eq!(ask(&mut backend, CursorIcon::Crosshair), CursorIcon::Crosshair);

    INPUT.before_script_reload(backend.play_session_mut().unwrap());
    assert_eq!(resolved(&mut backend), CursorIcon::Default);
    backend.exit().unwrap();
}

/// The shape a script of either language sets is the one the session's window
/// holds after the next frame, where the editor reads it. It ends with the
/// session: the next one starts from the arrow, though the last hid the
/// pointer.
#[test]
fn a_script_shape_reaches_the_sessions_window_and_ends_with_play() {
    let set_icon = |backend: &mut RuntimePlayBackend, icon: CursorIcon| {
        let world = backend.play_session_mut().unwrap().world_mut();
        let capabilities = *world.resource::<PointerCapabilities>();
        let icon = check_set_cursor_icon(capabilities, icon).expect("the session's window takes the shape");
        apply_set_cursor_icon(&mut world.resource_mut::<Input>(), None, GAME_WINDOW, icon);
    };
    let held = |backend: &mut RuntimePlayBackend| {
        backend.step(1).unwrap();
        let state = backend.play_session().unwrap().world().resource::<WindowState>();
        (state.cursor_icon, state.shows_cursor())
    };
    let mut backend = input_backend();
    for (icon, shows) in [
        (CursorIcon::Crosshair, true),
        (CursorIcon::Hidden, false),
        (CursorIcon::Default, true),
        (CursorIcon::Hidden, false),
    ] {
        set_icon(&mut backend, icon);
        assert_eq!(held(&mut backend), (icon, shows));
    }
    backend.exit().unwrap();

    enter_input_session(&mut backend);
    assert_eq!(held(&mut backend), (CursorIcon::Default, true));
    backend.exit().unwrap();
}
