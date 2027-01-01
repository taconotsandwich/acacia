use super::*;
use acacia_core::engine::window_id_from_raw;

#[test]
fn window_descriptor_default() {
    let desc = WindowDescriptor::default();
    assert_eq!(desc.title, "Acacia");
    assert_eq!(desc.size, WindowSize::new(1920, 1080));
    assert_eq!(desc.size.to_string(), "1920x1080");
    assert!(desc.resizable);
    assert!(!desc.transparent);
    assert!(desc.decorations);
    assert!(!desc.click_through);
    assert!(!desc.fit_primary_monitor);
    assert!(!desc.always_on_top);
    assert_eq!(desc.mode, WindowMode::Windowed);
    assert_eq!(desc.present_mode, PresentMode::On);
    assert!(desc.cursor_visible);
    assert_eq!(desc.cursor_lock_mode, CursorLockMode::None);
}

#[test]
fn window_state_default() {
    let state = WindowState::default();
    assert_eq!(state.id, PRIMARY_WINDOW_ID);
    assert_eq!(state.title, "Acacia");
    assert_eq!(state.width, 1920);
    assert!(state.focused);
    assert!(!state.close_requested);
    assert!(!state.resized);
    assert_eq!(state.fullscreen, WindowMode::Windowed);
    assert!(state.resizable);
    assert!(!state.transparent);
    assert!(state.decorations);
    assert!(!state.click_through);
    assert!(!state.fit_primary_monitor);
    assert!(!state.always_on_top);
    assert_eq!(state.present_mode, PresentMode::On);
    assert!(state.cursor_visible);
    assert_eq!(state.cursor_grab, CursorLockMode::None);
    assert!(!state.text_input_enabled);
}

#[test]
fn window_state_from_descriptor_copies_runtime_defaults() {
    let desc = WindowDescriptor {
        title: "Game".to_string(),
        size: WindowSize::new(1280, 720),
        resizable: false,
        transparent: true,
        decorations: false,
        click_through: true,
        fit_primary_monitor: true,
        always_on_top: true,
        mode: WindowMode::Borderless,
        present_mode: PresentMode::Mailbox,
        cursor_visible: false,
        cursor_lock_mode: CursorLockMode::Locked,
        theme: WindowTheme::Dark,
    };

    let state = WindowState::from_descriptor(&desc);

    assert_eq!(state.id, PRIMARY_WINDOW_ID);
    assert_eq!(state.title, "Game");
    assert_eq!(state.width, 1280);
    assert_eq!(state.height, 720);
    assert!(!state.resizable);
    assert!(state.transparent);
    assert!(!state.decorations);
    assert!(state.click_through);
    assert!(state.fit_primary_monitor);
    assert!(state.always_on_top);
    assert_eq!(state.fullscreen, WindowMode::Borderless);
    assert_eq!(state.present_mode, PresentMode::Mailbox);
    assert!(!state.cursor_visible);
    assert_eq!(state.cursor_grab, CursorLockMode::None);
    assert_eq!(state.theme, WindowTheme::Dark);
    assert_eq!(WindowDescriptor::default().theme, WindowTheme::System);
    assert_eq!(WindowState::default().theme, WindowTheme::System);
}

#[test]
fn set_theme_commands_target_primary_and_specified_window() {
    let mut commands = WindowCommands::default();
    commands.set_theme(WindowTheme::Dark);
    commands.set_theme_for(window_id_from_raw(7), WindowTheme::Light);
    assert_eq!(
        commands.queue,
        vec![
            WindowCommand::SetTheme {
                id: PRIMARY_WINDOW_ID,
                theme: WindowTheme::Dark,
            },
            WindowCommand::SetTheme {
                id: window_id_from_raw(7),
                theme: WindowTheme::Light,
            },
        ]
    );
}

#[test]
fn windows_default_contains_primary_window() {
    let windows = Windows::default();
    assert_eq!(windows.primary, PRIMARY_WINDOW_ID);
    assert_eq!(windows.len(), 1);
    assert!(windows.contains(PRIMARY_WINDOW_ID));
    assert_eq!(windows.primary().unwrap().id, PRIMARY_WINDOW_ID);
}

#[test]
fn windows_create_allocates_non_primary_ids() {
    let mut windows = Windows::default();
    let descriptor = WindowDescriptor {
        title: "Tool".to_string(),
        size: WindowSize::new(640, 480),
        ..WindowDescriptor::default()
    };

    let id = windows.create(&descriptor);

    assert_ne!(id, PRIMARY_WINDOW_ID);
    assert_eq!(windows.len(), 2);
    assert_eq!(windows.get(id).unwrap().title, "Tool");
    assert_eq!(windows.get(id).unwrap().width, 640);
}

#[test]
fn windows_remove_drops_secondary_but_keeps_primary() {
    let mut windows = Windows::default();
    let descriptor = WindowDescriptor {
        title: "Tool".to_string(),
        size: WindowSize::new(640, 480),
        ..WindowDescriptor::default()
    };
    let id = windows.create(&descriptor);

    let removed = windows.remove(id);

    assert!(removed.is_some());
    assert!(!windows.contains(id));
    assert_eq!(windows.len(), 1);
    assert!(windows.remove(PRIMARY_WINDOW_ID).is_none());
    assert!(windows.contains(PRIMARY_WINDOW_ID));
}

#[test]
fn the_id_of_a_closed_window_never_names_another() {
    let mut windows = Windows::default();
    let descriptor = WindowDescriptor::default();
    let first = windows.create(&descriptor);
    let second = windows.create(&descriptor);

    windows.remove(second);
    let third = windows.create(&descriptor);
    windows.remove(first);
    windows.remove(third);
    let fourth = windows.create(&descriptor);

    let ids = [PRIMARY_WINDOW_ID, first, second, third, fourth];
    assert!(ids.is_sorted_by(|a, b| a < b), "{ids:?}");
    assert_eq!(windows.get(second).map(|state| state.id), None);
}

#[test]
fn a_created_window_takes_an_id_past_one_a_host_listed() {
    let mut windows = Windows::default();
    let listed = window_id_from_raw(7);
    windows.insert(WindowState {
        id: listed,
        ..WindowState::default()
    });

    assert!(windows.create(&WindowDescriptor::default()) > listed);
}

#[test]
fn window_commands_queue() {
    let mut cmds = WindowCommands::default();
    cmds.set_title("Test");
    cmds.set_size(800, 600);
    cmds.set_fullscreen(WindowMode::Borderless);
    cmds.set_resizable(false);
    cmds.set_present_mode(PresentMode::Off);
    cmds.set_cursor_visible(false);
    cmds.close();
    assert_eq!(cmds.queue.len(), 7);
    assert!(matches!(
        cmds.queue[1],
        WindowCommand::SetSize {
            id: PRIMARY_WINDOW_ID,
            width: 800,
            height: 600
        }
    ));
    assert!(matches!(
        cmds.queue[4],
        WindowCommand::SetPresentMode {
            id: PRIMARY_WINDOW_ID,
            mode: PresentMode::Off
        }
    ));
    assert!(matches!(
        cmds.queue[6],
        WindowCommand::RequestClose { id: PRIMARY_WINDOW_ID }
    ));
}

#[test]
fn targeted_window_commands_preserve_id() {
    let id = window_id_from_raw(42);
    let mut cmds = WindowCommands::default();

    cmds.set_title_for(id, "Inspector");
    cmds.set_size_for(id, 320, 240);
    cmds.focus_for(id);
    cmds.focus();
    cmds.request_close_for(id);

    assert!(matches!(
        &cmds.queue[0],
        WindowCommand::SetTitle {
            id: command_id,
            title
        } if *command_id == id && title == "Inspector"
    ));
    assert!(matches!(
        cmds.queue[1],
        WindowCommand::SetSize {
            id: command_id,
            width: 320,
            height: 240
        } if command_id == id
    ));
    assert!(matches!(cmds.queue[2], WindowCommand::Focus { id: command_id } if command_id == id));
    assert!(matches!(
        cmds.queue[3],
        WindowCommand::Focus { id: command_id } if command_id == PRIMARY_WINDOW_ID
    ));
    assert!(matches!(
        cmds.queue[4],
        WindowCommand::RequestClose { id: command_id } if command_id == id
    ));
}

#[test]
fn window_commands_default_empty() {
    let cmds = WindowCommands::default();
    assert!(cmds.queue.is_empty());
}

#[test]
fn window_events_queue_preserves_window_ids() {
    let mut events = WindowEvents::default();
    events.push(
        window_id_from_raw(7),
        WindowEventKind::Resized {
            width: 800,
            height: 600,
        },
    );
    events.push(window_id_from_raw(2), WindowEventKind::Focused(false));

    let drained: Vec<_> = events.drain().collect();

    assert_eq!(drained.len(), 2);
    assert_eq!(drained[0].id, window_id_from_raw(7));
    assert_eq!(
        drained[0].kind,
        WindowEventKind::Resized {
            width: 800,
            height: 600
        }
    );
    assert_eq!(drained[1].id, window_id_from_raw(2));
    assert_eq!(drained[1].kind, WindowEventKind::Focused(false));
    assert!(events.queue.is_empty());
}

/// A window starts drawing the pointer the way the platform does, so nothing
/// has to state a shape before one is asked for.
#[test]
fn a_window_starts_with_the_platform_cursor() {
    assert_eq!(WindowState::default().cursor_icon, CursorIcon::Default);
    assert_eq!(
        WindowState::from_descriptor(&WindowDescriptor::default()).cursor_icon,
        CursorIcon::Default
    );
}

/// The shape is asked for per window, so a second window's pointer is not the
/// primary one's.
#[test]
fn a_cursor_shape_is_asked_of_one_window() {
    let id = window_id_from_raw(7);
    let mut cmds = WindowCommands::default();

    cmds.set_cursor_icon(CursorIcon::Text);
    cmds.set_cursor_icon_for(id, CursorIcon::Hidden);

    assert_eq!(
        cmds.queue,
        vec![
            WindowCommand::SetCursorIcon {
                id: PRIMARY_WINDOW_ID,
                icon: CursorIcon::Text,
            },
            WindowCommand::SetCursorIcon {
                id,
                icon: CursorIcon::Hidden,
            },
        ]
    );
}

#[test]
fn only_window_zero_is_primary() {
    assert!(PRIMARY_WINDOW_ID.is_primary());
    assert!(!window_id_from_raw(7).is_primary());
}

/// The primary state is copied in under the primary id, whatever id the copy
/// carried, so it never adds a window.
#[test]
fn syncing_the_primary_state_replaces_the_primary_window() {
    let mut windows = Windows::default();
    let state = WindowState {
        id: window_id_from_raw(9),
        title: "Synced".to_string(),
        width: 640,
        ..WindowState::default()
    };

    windows.sync_primary_state(&state);

    let primary = windows.primary().expect("primary window");
    assert_eq!(primary.id, PRIMARY_WINDOW_ID);
    assert_eq!(primary.title, "Synced");
    assert_eq!(primary.width, 640);
    assert_eq!(windows.len(), 1);
    assert!(!windows.contains(window_id_from_raw(9)));
}

#[test]
fn a_cursor_grab_is_asked_of_one_window() {
    let id = window_id_from_raw(3);
    let mut cmds = WindowCommands::default();

    cmds.set_cursor_grab(CursorLockMode::Locked);
    cmds.set_cursor_grab_for(id, CursorLockMode::Confined);

    assert_eq!(
        cmds.queue,
        vec![
            WindowCommand::SetCursorGrab {
                id: PRIMARY_WINDOW_ID,
                mode: CursorLockMode::Locked,
            },
            WindowCommand::SetCursorGrab {
                id,
                mode: CursorLockMode::Confined,
            },
        ]
    );
}
