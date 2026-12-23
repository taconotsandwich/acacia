use acacia_app::{PresentMode, WindowMode};
use acacia_input_core::cursor::CursorState;

use super::*;

const POINTER: PointerCapabilities = PointerCapabilities {
    visibility: true,
    icons: true,
    locked: true,
    confined: true,
    click_through: true,
    custom_images: true,
};

/// Settings that differ from the default window in every field a window reads.
fn settings() -> PlayerSettings {
    PlayerSettings {
        default_width: 1280,
        default_height: 720,
        fullscreen_mode: WindowMode::Borderless,
        resizable: false,
        transparent: true,
        decorations: false,
        click_through: true,
        fit_primary_monitor: true,
        always_on_top: true,
        present_mode: PresentMode::Mailbox,
        default_cursor_visible: false,
        default_cursor_lock_mode: CursorLockMode::Locked,
        ..PlayerSettings::default()
    }
}

fn world(state: WindowState, pointer: PointerCapabilities) -> World {
    let mut world = World::new();
    world.insert_resource(settings());
    world.insert_resource(pointer);
    world.insert_resource(Windows::from_primary(state.clone()));
    world.insert_resource(state);
    world
}

fn held(world: &World) -> WindowState {
    let state = world.resource::<WindowState>().clone();
    assert_eq!(
        world.resource::<Windows>().primary(),
        Some(&state),
        "the window list holds the same window"
    );
    state
}

#[test]
fn the_games_window_becomes_the_one_the_player_settings_describe() {
    let mut world = world(
        WindowState {
            scale_factor: 2.0,
            focused: false,
            theme: WindowTheme::Dark,
            ..WindowState::default()
        },
        POINTER,
    );
    world.insert_resource(CursorState::new());

    apply_player_settings(&mut world, "Harbour");

    assert_eq!(
        held(&world),
        WindowState {
            title: "Harbour".to_string(),
            width: 1280,
            height: 720,
            fullscreen: WindowMode::Borderless,
            resizable: false,
            transparent: true,
            decorations: false,
            click_through: true,
            fit_primary_monitor: true,
            always_on_top: true,
            present_mode: PresentMode::Mailbox,
            cursor_visible: false,
            cursor_grab: CursorLockMode::Locked,
            scale_factor: 2.0,
            focused: false,
            theme: WindowTheme::Dark,
            ..WindowState::default()
        },
        "what the settings do not say stays the window's own"
    );
    let cursor = world.resource::<CursorState>();
    assert_eq!(
        (cursor.visible, cursor.lock_mode, cursor.dirty),
        (false, CursorLockMode::Locked, false),
        "the input API reads the cursor the window holds, as one already applied"
    );
}

#[test]
fn a_project_without_a_name_keeps_the_windows_title() {
    let mut world = world(WindowState::default(), POINTER);
    apply_player_settings(&mut world, "");
    assert_eq!(held(&world).title, "Acacia");
}

#[test]
fn a_world_without_a_window_gets_none() {
    let mut world = World::new();
    world.insert_resource(settings());
    apply_player_settings(&mut world, "Harbour");
    assert!(world.get_resource::<WindowState>().is_none());
    assert!(world.get_resource::<Windows>().is_none());
}

#[test]
fn a_pointer_that_cannot_hide_or_lock_stays_shown_and_free() {
    let mut world = world(WindowState::default(), PointerCapabilities::default());
    apply_player_settings(&mut world, "Harbour");
    let state = held(&world);
    assert_eq!((state.cursor_visible, state.cursor_grab), (true, CursorLockMode::None));
}

#[test]
fn a_reset_cursor_is_the_one_the_player_opens_with() {
    let mut world = world(WindowState::default(), POINTER);
    record_primary_pointer(
        &mut world,
        &[
            WindowCommand::SetCursorIcon {
                id: PRIMARY_WINDOW_ID,
                icon: CursorIcon::Crosshair,
            },
            WindowCommand::SetCursorGrab {
                id: PRIMARY_WINDOW_ID,
                mode: CursorLockMode::Confined,
            },
        ],
    );
    let state = held(&world);
    assert_eq!(
        (state.cursor_icon, state.cursor_visible, state.cursor_grab),
        (CursorIcon::Crosshair, true, CursorLockMode::Confined)
    );

    reset_player_cursor(&mut world);

    let state = held(&world);
    assert_eq!(
        (state.cursor_icon, state.cursor_visible, state.cursor_grab),
        (CursorIcon::Default, false, CursorLockMode::Locked)
    );
}
