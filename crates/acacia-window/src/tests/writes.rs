use acacia_app::{PresentMode, WindowMode};
use acacia_core::CursorLockMode;
use acacia_core::engine::window_id_from_raw;
use acacia_ecs::World;

use super::*;
use crate::{
    PRIMARY_WINDOW_ID, PointerCapabilities, ScreenOrientations, WindowCommand, WindowCommands, WindowDescriptor,
    WindowEvent, WindowEventKind, WindowInputFrames, WindowSize, WindowState, WindowTheme, Windows,
};

fn every_pointer_capability() -> PointerCapabilities {
    PointerCapabilities {
        visibility: true,
        icons: true,
        locked: true,
        confined: true,
        click_through: true,
        custom_images: true,
    }
}

fn world() -> World {
    let mut world = World::new();
    let state = WindowState {
        title: "Harbour".to_string(),
        ..WindowState::default()
    };
    world.insert_resource(Windows::from_primary(state.clone()));
    world.insert_resource(state);
    world.insert_resource(WindowCommands::default());
    world.insert_resource(every_pointer_capability());
    world
}

fn checked(command: WindowCommand) -> CheckedWindowCommand {
    check_window_command(&Windows::default(), every_pointer_capability(), None, command).unwrap()
}

#[test]
fn a_write_is_checked_before_the_window_is_looked_up() {
    let windows = Windows::default();
    let capabilities = every_pointer_capability();
    let gone = window_id_from_raw(9);

    let check = |command| check_window_command(&windows, capabilities, None, command).map(|checked| checked.id());

    assert_eq!(
        check(WindowCommand::SetTitle {
            id: gone,
            title: " \t".to_string()
        }),
        Err(WindowError::EmptyTitle)
    );
    assert_eq!(
        check(WindowCommand::SetSize {
            id: gone,
            width: 640,
            height: 0
        }),
        Err(WindowError::EmptySize)
    );
    assert_eq!(
        check(WindowCommand::SetSize {
            id: gone,
            width: 0,
            height: 480
        }),
        Err(WindowError::EmptySize)
    );
    assert_eq!(
        check(WindowCommand::RequestClose { id: gone }),
        Err(WindowError::UnknownWindow(gone))
    );
    assert_eq!(
        check(WindowCommand::SetTitle {
            id: PRIMARY_WINDOW_ID,
            title: "Lighthouse".to_string()
        }),
        Ok(PRIMARY_WINDOW_ID)
    );
}

#[test]
fn a_cursor_write_is_checked_against_the_pointer_but_a_grab_is_left_to_the_platform() {
    let windows = Windows::default();
    let none = PointerCapabilities::default();
    let id = PRIMARY_WINDOW_ID;

    let refused = check_window_command(
        &windows,
        none,
        None,
        WindowCommand::SetCursorVisible { id, visible: false },
    );
    assert_eq!(
        refused.map(|checked| checked.id()),
        Err(WindowError::UnsupportedPointer(
            "pointer operation Visibility(false) is not supported by this window backend".to_string()
        ))
    );
    assert!(
        check_window_command(
            &windows,
            none,
            None,
            WindowCommand::SetCursorVisible { id, visible: true }
        )
        .is_ok()
    );
    assert!(
        check_window_command(
            &windows,
            none,
            None,
            WindowCommand::SetCursorGrab {
                id,
                mode: CursorLockMode::Locked
            }
        )
        .is_ok()
    );
}

#[test]
fn applying_a_write_records_what_it_changes_in_the_windows_state() {
    let id = PRIMARY_WINDOW_ID;
    let mut state = WindowState::default();

    for command in [
        WindowCommand::SetTitle {
            id,
            title: "Lighthouse".to_string(),
        },
        WindowCommand::SetSize {
            id,
            width: 800,
            height: 600,
        },
        WindowCommand::SetFullscreen {
            id,
            mode: WindowMode::Exclusive,
        },
        WindowCommand::SetResizable { id, resizable: false },
        WindowCommand::SetPresentMode {
            id,
            mode: PresentMode::Mailbox,
        },
        WindowCommand::SetTheme {
            id,
            theme: WindowTheme::Dark,
        },
        WindowCommand::SetMinSize {
            id,
            size: Some([320, 240]),
        },
        WindowCommand::SetMaxSize {
            id,
            size: Some([800, 600]),
        },
        WindowCommand::SetPosition {
            id,
            position: [-40, 120],
        },
        WindowCommand::SetMaximized { id, maximized: true },
        WindowCommand::RequestClose { id },
    ] {
        apply_window_command_state(&mut state, &checked(command));
    }

    assert_eq!(state.title, "Lighthouse");
    assert_eq!((state.width, state.height), (800, 600));
    assert_eq!(state.min_size, Some([320, 240]));
    assert_eq!(state.max_size, Some([800, 600]));
    assert_eq!(state.desktop_origin, Some([-40, 120]));
    assert!(state.maximized);
    assert!(state.resized);
    assert_eq!(state.fullscreen, WindowMode::Exclusive);
    assert!(!state.resizable);
    assert_eq!(state.present_mode, PresentMode::Mailbox);
    assert_eq!(state.theme, WindowTheme::Dark);
    assert!(state.close_requested);
}

#[test]
fn clearing_the_minimum_size_or_restoring_the_window_records_it() {
    let id = PRIMARY_WINDOW_ID;
    let mut state = WindowState {
        min_size: Some([320, 240]),
        max_size: Some([800, 600]),
        maximized: true,
        ..WindowState::default()
    };

    apply_window_command_state(&mut state, &checked(WindowCommand::SetMinSize { id, size: None }));
    apply_window_command_state(&mut state, &checked(WindowCommand::SetMaxSize { id, size: None }));
    apply_window_command_state(
        &mut state,
        &checked(WindowCommand::SetMaximized { id, maximized: false }),
    );

    assert_eq!(state, WindowState::default());
}

#[test]
fn a_cursor_write_leaves_the_state_to_the_platform() {
    let id = PRIMARY_WINDOW_ID;
    let mut state = WindowState::default();

    apply_window_command_state(
        &mut state,
        &checked(WindowCommand::SetCursorVisible { id, visible: false }),
    );
    apply_window_command_state(
        &mut state,
        &checked(WindowCommand::SetCursorGrab {
            id,
            mode: CursorLockMode::Locked,
        }),
    );

    assert_eq!(state, WindowState::default());
}

#[test]
fn a_write_to_the_main_window_reaches_its_state_its_list_entry_and_the_queue() {
    let mut world = world();

    write_window(
        &mut world,
        WindowCommand::SetTitle {
            id: PRIMARY_WINDOW_ID,
            title: "Lighthouse".to_string(),
        },
    )
    .unwrap();

    let state = world.resource::<WindowState>().clone();
    assert_eq!(state.title, "Lighthouse");
    assert_eq!(world.resource::<Windows>().primary(), Some(&state));
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [WindowCommand::SetTitle {
            id: PRIMARY_WINDOW_ID,
            title: "Lighthouse".to_string()
        }]
    );
}

#[test]
fn a_write_to_another_window_reaches_only_its_list_entry() {
    let mut world = world();
    let map = create_window(&mut world, WindowDescriptor::default()).unwrap();
    world.resource_mut::<WindowCommands>().queue.clear();

    write_window(
        &mut world,
        WindowCommand::SetTitle {
            id: map,
            title: "Map".to_string(),
        },
    )
    .unwrap();

    assert_eq!(world.resource::<Windows>().get(map).unwrap().title, "Map");
    assert_eq!(world.resource::<WindowState>().title, "Harbour");
    assert_eq!(world.resource::<Windows>().primary().unwrap().title, "Harbour");
    assert_eq!(world.resource::<WindowCommands>().queue.len(), 1);
}

#[test]
fn a_refused_write_reaches_nothing() {
    let mut world = world();

    let refused = write_window(
        &mut world,
        WindowCommand::SetTitle {
            id: PRIMARY_WINDOW_ID,
            title: String::new(),
        },
    );

    assert_eq!(refused, Err(WindowError::EmptyTitle));
    assert_eq!(world.resource::<WindowState>().title, "Harbour");
    assert!(world.resource::<WindowCommands>().queue.is_empty());
}

#[test]
fn a_world_without_window_resources_refuses_writes() {
    let mut world = World::new();
    let close = WindowCommand::RequestClose { id: PRIMARY_WINDOW_ID };

    assert_eq!(
        write_window(&mut world, close.clone()),
        Err(WindowError::MissingResource("Windows"))
    );
    world.insert_resource(Windows::default());
    assert_eq!(
        write_window(&mut world, close),
        Err(WindowError::MissingResource("WindowCommands"))
    );
    assert_eq!(
        create_window(&mut world, WindowDescriptor::default()),
        Err(WindowError::MissingResource("WindowCommands"))
    );
    world.remove_resource::<Windows>();
    world.insert_resource(WindowCommands::default());
    assert_eq!(
        create_window(&mut world, WindowDescriptor::default()),
        Err(WindowError::MissingResource("Windows"))
    );
}

#[test]
fn a_created_window_is_listed_and_queued() {
    let mut world = world();
    let descriptor = WindowDescriptor {
        title: "Map".to_string(),
        present_mode: PresentMode::Off,
        ..WindowDescriptor::default()
    };

    let map = create_window(&mut world, descriptor.clone()).unwrap();

    assert_ne!(map, PRIMARY_WINDOW_ID);
    assert_eq!(world.resource::<Windows>().get(map).unwrap().title, "Map");
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [WindowCommand::Create { id: map, descriptor }]
    );
}

#[test]
fn the_values_of_a_write_or_a_window_to_open_are_judged_without_a_window() {
    let gone = window_id_from_raw(9);
    let title = |title: &str| WindowCommand::SetTitle {
        id: gone,
        title: title.to_string(),
    };
    let size = |width, height| WindowCommand::SetSize {
        id: gone,
        width,
        height,
    };

    assert_eq!(check_window_command_values(&title(" \t")), Err(WindowError::EmptyTitle));
    assert_eq!(check_window_command_values(&title("Lighthouse")), Ok(()));
    assert_eq!(check_window_command_values(&size(640, 0)), Err(WindowError::EmptySize));
    assert_eq!(check_window_command_values(&size(0, 480)), Err(WindowError::EmptySize));
    assert_eq!(check_window_command_values(&size(640, 480)), Ok(()));
    let min_size = |size| WindowCommand::SetMinSize { id: gone, size };
    assert_eq!(
        check_window_command_values(&min_size(Some([320, 0]))),
        Err(WindowError::EmptySize)
    );
    assert_eq!(
        check_window_command_values(&min_size(Some([0, 240]))),
        Err(WindowError::EmptySize)
    );
    assert_eq!(check_window_command_values(&min_size(Some([320, 240]))), Ok(()));
    assert_eq!(check_window_command_values(&min_size(None)), Ok(()));
    let max_size = |size| WindowCommand::SetMaxSize { id: gone, size };
    assert_eq!(
        check_window_command_values(&max_size(Some([640, 0]))),
        Err(WindowError::EmptySize)
    );
    assert_eq!(
        check_window_command_values(&max_size(Some([0, 480]))),
        Err(WindowError::EmptySize)
    );
    assert_eq!(check_window_command_values(&max_size(Some([640, 480]))), Ok(()));
    assert_eq!(check_window_command_values(&max_size(None)), Ok(()));
    assert_eq!(
        check_window_command_values(&WindowCommand::RequestClose { id: gone }),
        Ok(())
    );

    let open = WindowDescriptor::default();
    assert_eq!(check_window_descriptor_values(&open), Ok(()));
    assert_eq!(
        check_window_descriptor_values(&WindowDescriptor {
            title: "  ".to_string(),
            ..open.clone()
        }),
        Err(WindowError::EmptyTitle)
    );
    assert_eq!(
        check_window_descriptor_values(&WindowDescriptor {
            size: WindowSize::new(0, 1),
            ..open.clone()
        }),
        Err(WindowError::EmptySize)
    );
    assert_eq!(
        check_window_descriptor_values(&WindowDescriptor {
            size: WindowSize::new(1, 0),
            ..open
        }),
        Err(WindowError::EmptySize)
    );
}

#[test]
fn a_window_to_open_is_checked() {
    let none = PointerCapabilities::default();
    let check = |descriptor| check_create_window(none, descriptor).map(|_| ());

    assert_eq!(
        check(WindowDescriptor {
            title: "  ".to_string(),
            ..WindowDescriptor::default()
        }),
        Err(WindowError::EmptyTitle)
    );
    assert_eq!(
        check(WindowDescriptor {
            size: WindowSize::new(1, 0),
            ..WindowDescriptor::default()
        }),
        Err(WindowError::EmptySize)
    );
    assert_eq!(
        check(WindowDescriptor {
            size: WindowSize::new(0, 1),
            ..WindowDescriptor::default()
        }),
        Err(WindowError::EmptySize)
    );
    assert!(matches!(
        check(WindowDescriptor {
            cursor_visible: false,
            ..WindowDescriptor::default()
        }),
        Err(WindowError::UnsupportedPointer(_))
    ));
    assert_eq!(check(WindowDescriptor::default()), Ok(()));
}

#[test]
fn a_window_reads_its_list_entry_or_for_the_main_window_its_state() {
    let main = WindowState {
        title: "Harbour".to_string(),
        ..WindowState::default()
    };
    let listed = Windows::from_primary(WindowState {
        title: "Listed".to_string(),
        ..WindowState::default()
    });
    let mut unlisted = Windows::default();
    unlisted.states.clear();
    let title = |windows, primary, id| read_window_state(windows, primary, id, |state| state.title.clone());

    assert_eq!(
        title(Some(&listed), Some(&main), PRIMARY_WINDOW_ID).as_deref(),
        Some("Listed")
    );
    assert_eq!(
        title(Some(&unlisted), Some(&main), PRIMARY_WINDOW_ID).as_deref(),
        Some("Harbour")
    );
    assert_eq!(title(None, Some(&main), PRIMARY_WINDOW_ID).as_deref(), Some("Harbour"));
    assert_eq!(title(None, None, PRIMARY_WINDOW_ID), Some(WindowState::default().title));
    assert_eq!(title(Some(&listed), Some(&main), window_id_from_raw(4)), None);
    assert_eq!(title(None, Some(&main), window_id_from_raw(4)), None);
}

#[test]
fn the_window_ids_are_the_listed_ones_or_the_main_window() {
    let mut windows = Windows::default();
    let map = windows.create(&WindowDescriptor::default());

    assert_eq!(window_ids(Some(&windows)), [PRIMARY_WINDOW_ID, map]);
    assert_eq!(window_ids(None), [PRIMARY_WINDOW_ID]);
}

#[test]
fn dropped_files_read_empty_for_a_quiet_window_and_none_for_a_gone_one() {
    let windows = Windows::from_primary(WindowState::default());
    let mut frames = WindowInputFrames::default();
    frames.ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::FileDropped("/saves/one.sav".to_owned()),
    });

    let read = |frames, id| read_dropped_files(Some(&windows), None, frames, id).map(<[String]>::to_vec);
    assert_eq!(
        read(Some(&frames), PRIMARY_WINDOW_ID),
        Some(vec!["/saves/one.sav".to_owned()])
    );
    assert_eq!(read(None, PRIMARY_WINDOW_ID), Some(Vec::new()));
    assert_eq!(read(Some(&frames), window_id_from_raw(9)), None);
}

#[test]
fn set_keep_screen_awake_queues_request_without_eagerly_changing_applied_state() {
    let mut world = world();
    assert!(!world.resource::<WindowState>().keep_screen_awake);
    assert_eq!(
        write_window(
            &mut world,
            WindowCommand::SetKeepScreenAwake {
                id: PRIMARY_WINDOW_ID,
                keep_awake: true,
            },
        ),
        Ok(())
    );
    assert!(
        !world.resource::<WindowState>().keep_screen_awake,
        "keep_screen_awake reflects only what the platform applied"
    );
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        vec![WindowCommand::SetKeepScreenAwake {
            id: PRIMARY_WINDOW_ID,
            keep_awake: true,
        }]
    );
    assert_eq!(
        write_window(
            &mut world,
            WindowCommand::SetKeepScreenAwake {
                id: window_id_from_raw(99),
                keep_awake: true,
            },
        ),
        Err(WindowError::UnknownWindow(window_id_from_raw(99)))
    );
}

#[test]
fn set_allowed_orientations_queues_the_set_and_leaves_the_applied_one() {
    let mut world = world();
    let landscape = ScreenOrientations::LANDSCAPE_LEFT | ScreenOrientations::LANDSCAPE_RIGHT;
    assert_eq!(
        write_window(
            &mut world,
            WindowCommand::SetAllowedOrientations {
                id: PRIMARY_WINDOW_ID,
                allowed: landscape,
            },
        ),
        Ok(())
    );
    assert_eq!(
        world.resource::<WindowState>().allowed_orientations,
        ScreenOrientations::ALL,
        "allowed_orientations reflects only what the platform applied"
    );
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        vec![WindowCommand::SetAllowedOrientations {
            id: PRIMARY_WINDOW_ID,
            allowed: landscape,
        }]
    );

    let mut commands = WindowCommands::default();
    commands.set_allowed_orientations_for(window_id_from_raw(4), ScreenOrientations::PORTRAIT);
    assert_eq!(
        commands.queue,
        vec![WindowCommand::SetAllowedOrientations {
            id: window_id_from_raw(4),
            allowed: ScreenOrientations::PORTRAIT,
        }]
    );
    assert_eq!(commands.queue[0].id(), window_id_from_raw(4));
}

#[test]
fn an_empty_set_of_allowed_orientations_is_refused_before_the_window_is_looked_up() {
    let mut world = world();
    for id in [PRIMARY_WINDOW_ID, window_id_from_raw(99)] {
        let command = WindowCommand::SetAllowedOrientations {
            id,
            allowed: ScreenOrientations::NONE,
        };
        assert_eq!(
            check_window_command_values(&command),
            Err(WindowError::EmptyOrientations)
        );
        assert_eq!(write_window(&mut world, command), Err(WindowError::EmptyOrientations));
    }
    assert!(world.resource::<WindowCommands>().queue.is_empty());
    assert_eq!(
        check_window_command_values(&WindowCommand::SetAllowedOrientations {
            id: PRIMARY_WINDOW_ID,
            allowed: ScreenOrientations::PORTRAIT_UPSIDE_DOWN,
        }),
        Ok(())
    );
    assert_eq!(
        write_window(
            &mut world,
            WindowCommand::SetAllowedOrientations {
                id: window_id_from_raw(99),
                allowed: ScreenOrientations::ALL,
            },
        ),
        Err(WindowError::UnknownWindow(window_id_from_raw(99)))
    );
    assert_eq!(
        WindowError::EmptyOrientations.to_string(),
        "the allowed orientations must hold at least one orientation"
    );
}
