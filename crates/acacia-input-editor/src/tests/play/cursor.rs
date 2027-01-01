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

    INPUT.before_script_reload(backend.play_session_mut().unwrap().world_mut());
    assert_eq!(resolved(&mut backend), CursorIcon::Default);
    backend.exit().unwrap();
}

/// A refused reload leaves the running scripts' cursor shape and picture alone.
#[test]
fn a_refused_script_reload_keeps_the_shape_a_script_asked_for() {
    let mut backend = input_backend();
    backend.play_session_mut().unwrap().mark_scripts_running_for_tests();
    assert_eq!(ask(&mut backend, CursorIcon::Crosshair), CursorIcon::Crosshair);
    #[cfg(feature = "host")]
    {
        let picture = acacia_core::engine::texture_ref_from_parts(acacia_core::engine::TextureRefParts::Texture(
            acacia_core::AssetId::from_stable_name("assets/cursor.png"),
        ));
        let world = backend.play_session_mut().unwrap().world_mut();
        let mut cursor = CursorState::new();
        cursor.set_custom(GAME_WINDOW, picture, 0.0, 0.0, acacia_input::cursor::CursorMode::Auto);
        world.insert_resource(cursor);
    }

    backend
        .play_session_mut()
        .unwrap()
        .set_managed_reload_for_tests(|_, _| Err("the rebuilt scripts cannot be loaded".to_owned()));
    assert!(backend.reload_scripts(std::path::Path::new(".")).is_err());

    assert_eq!(
        resolved(&mut backend),
        CursorIcon::Crosshair,
        "a refused reload keeps the cursor shape the live scripts asked for"
    );
    #[cfg(feature = "host")]
    assert!(
        backend
            .play_session()
            .unwrap()
            .world()
            .resource::<CursorState>()
            .is_picture_pending(),
        "a refused reload keeps the custom cursor picture the live scripts asked for"
    );

    INPUT.before_script_reload(backend.play_session_mut().unwrap().world_mut());

    assert_eq!(resolved(&mut backend), CursorIcon::Default);
    #[cfg(feature = "host")]
    assert!(
        !backend
            .play_session()
            .unwrap()
            .world()
            .resource::<CursorState>()
            .is_picture_pending(),
        "a reload that commits drops the custom cursor picture"
    );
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
        apply_set_cursor_icon(&mut world.resource_mut::<Input>(), GAME_WINDOW, icon);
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
