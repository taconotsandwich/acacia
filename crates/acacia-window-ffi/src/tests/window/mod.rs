use super::*;
use crate::ffi_types::FfiWindowDescriptor;
use acacia_app::{PresentMode, WindowMode};
use acacia_core::CursorLockMode;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_window::{
    CursorIcon, PRIMARY_WINDOW_ID, PointerCapabilities, WindowCommand, WindowCommands, WindowDescriptor, WindowEvent,
    WindowEventKind, WindowInputFrames, WindowSafeArea, WindowState, WindowTheme, Windows,
};

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(PointerCapabilities {
        visibility: true,
        icons: true,
        locked: true,
        confined: true,
        click_through: true,
        custom_images: false,
    });
    world.insert_resource(WindowState {
        id: PRIMARY_WINDOW_ID,
        title: "Initial".to_string(),
        width: 1280,
        height: 720,
        scale_factor: 2.0,
        desktop_origin: None,
        pixels_per_inch: None,
        focused: false,
        minimized: true,
        presentation_wait_seconds: 0.75,
        close_requested: false,
        resized: true,
        fullscreen: WindowMode::Windowed,
        resizable: true,
        transparent: false,
        decorations: true,
        click_through: false,
        fit_primary_monitor: false,
        always_on_top: false,
        present_mode: PresentMode::On,
        cursor_visible: true,
        cursor_grab: CursorLockMode::None,
        cursor_icon: CursorIcon::Default,
        cursor_image: None,
        text_input_enabled: false,
        ime_candidate_area: None,
        safe_area: WindowSafeArea::NONE,
        ..WindowState::default()
    });
    world.insert_resource(WindowCommands::default());
    world
}

#[test]
fn window_reads_runtime_state() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_window_get_width_by_id(PRIMARY_WINDOW_ID.value()), 1280);
        assert_eq!(acacia_window_get_height_by_id(PRIMARY_WINDOW_ID.value()), 720);
        assert_eq!(acacia_window_get_scale_factor_by_id(PRIMARY_WINDOW_ID.value()), 2.0);
        assert_eq!(acacia_window_is_focused_by_id(PRIMARY_WINDOW_ID.value()), 0);
        assert_eq!(acacia_window_is_minimized_by_id(PRIMARY_WINDOW_ID.value()), 1);
        assert_eq!(
            acacia_window_get_presentation_wait_seconds_by_id(PRIMARY_WINDOW_ID.value()),
            0.75
        );
        assert!(acacia_window_get_presentation_wait_seconds_by_id(999).is_nan());
        assert_eq!(acacia_window_is_resized_this_frame_by_id(PRIMARY_WINDOW_ID.value()), 1);
    })
    .expect("no world is bound");
}

#[test]
fn window_title_uses_buffer_contract() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        // SAFETY: a null buffer with capacity zero is a length query.
        let required = unsafe { acacia_window_get_title_by_id(PRIMARY_WINDOW_ID.value(), std::ptr::null_mut(), 0) };
        assert_eq!(required, -7);

        let mut bytes = [0_u8; 7];
        // SAFETY: `bytes` holds `bytes.len()` writable bytes.
        let written =
            unsafe { acacia_window_get_title_by_id(PRIMARY_WINDOW_ID.value(), bytes.as_mut_ptr(), bytes.len() as i32) };
        assert_eq!(written, 7);
        assert_eq!(std::str::from_utf8(&bytes).unwrap(), "Initial");
    })
    .expect("no world is bound");
}

#[test]
fn window_setters_update_state_and_queue_backend_commands() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let title = b"Game";
        assert_eq!(
            // SAFETY: `title` holds `title.len()` readable bytes.
            unsafe { acacia_window_set_title_by_id(PRIMARY_WINDOW_ID.value(), title.as_ptr(), title.len() as i32,) },
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_size_by_id(PRIMARY_WINDOW_ID.value(), 800, 600),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_mode_by_id(PRIMARY_WINDOW_ID.value(), 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_resizable_by_id(PRIMARY_WINDOW_ID.value(), 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_present_mode_by_id(PRIMARY_WINDOW_ID.value(), 3),
            StatusCode::Ok
        );
        assert_eq!(acacia_window_get_present_mode_by_id(PRIMARY_WINDOW_ID.value()), 3);
        assert_eq!(
            acacia_window_set_present_mode_by_id(PRIMARY_WINDOW_ID.value(), 4),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "invalid present mode");
        assert_eq!(acacia_window_get_present_mode_by_id(999), FFI_ERROR_ENUM);
        assert_eq!(
            acacia_window_set_theme_by_id(PRIMARY_WINDOW_ID.value(), 1),
            StatusCode::Ok
        );
        assert_eq!(acacia_window_get_theme_by_id(PRIMARY_WINDOW_ID.value()), 1);
        assert_eq!(
            acacia_window_set_theme_by_id(PRIMARY_WINDOW_ID.value(), 3),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "invalid window theme");
        assert_eq!(acacia_window_get_theme_by_id(999), FFI_ERROR_ENUM);
        assert_eq!(
            [WindowTheme::System, WindowTheme::Light, WindowTheme::Dark].map(window_theme_to_u8),
            [0, 1, 2]
        );
        assert_eq!(
            acacia_window_set_cursor_visible_by_id(PRIMARY_WINDOW_ID.value(), 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_cursor_lock_mode_by_id(PRIMARY_WINDOW_ID.value(), 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_request_close_by_id(PRIMARY_WINDOW_ID.value()),
            StatusCode::Ok
        );

        scope.with_mut(|world| {
            let state = world.resource::<WindowState>();
            assert_eq!(state.title, "Game");
            assert_eq!(state.width, 800);
            assert_eq!(state.height, 600);
            assert_eq!(state.fullscreen, WindowMode::Borderless);
            assert!(!state.resizable);
            assert_eq!(state.present_mode, PresentMode::Mailbox);
            assert_eq!(state.theme, WindowTheme::Light);
            // Queue acceptance is not evidence that the OS applied the request.
            assert!(state.cursor_visible);
            assert_eq!(state.cursor_grab, CursorLockMode::None);
            assert!(state.close_requested);
        });
        scope.with_mut(|world| {
            let windows = world.resource::<Windows>();
            let primary = windows.primary().unwrap();
            assert_eq!(primary.title, "Game");
            assert_eq!(primary.width, 800);
            assert!(primary.close_requested);
            assert!(primary.cursor_visible);
            assert_eq!(primary.cursor_grab, CursorLockMode::None);
        });
        scope.with_mut(|world| assert_eq!(world.resource::<WindowCommands>().queue.len(), 9));
    })
    .expect("no world is bound");
}

#[test]
fn window_geometry_reads_and_writes_through_the_engine() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = PRIMARY_WINDOW_ID.value();
        let (mut width, mut height) = (0_i32, 0_i32);
        let (mut x, mut y) = (0_i32, 0_i32);

        assert_eq!(acacia_window_is_maximized_by_id(id), 0);
        assert_eq!(
            acacia_window_get_min_size_by_id(id, Out::from(&mut width), Out::from(&mut height)),
            0
        );
        assert_eq!(
            acacia_window_get_position_by_id(id, Out::from(&mut x), Out::from(&mut y)),
            0
        );

        assert_eq!(acacia_window_set_maximized_by_id(id, 1), StatusCode::Ok);
        assert_eq!(acacia_window_set_min_size_by_id(id, 1, 640, 360), StatusCode::Ok);
        assert_eq!(acacia_window_set_position_by_id(id, -20, 48), StatusCode::Ok);

        assert_eq!(acacia_window_is_maximized_by_id(id), 1);
        assert_eq!(
            acacia_window_get_min_size_by_id(id, Out::from(&mut width), Out::from(&mut height)),
            1
        );
        assert_eq!((width, height), (640, 360));
        assert_eq!(
            acacia_window_get_position_by_id(id, Out::from(&mut x), Out::from(&mut y)),
            1
        );
        assert_eq!((x, y), (-20, 48));

        assert_eq!(acacia_window_set_min_size_by_id(id, 0, 0, 0), StatusCode::Ok);
        assert_eq!(
            acacia_window_get_min_size_by_id(id, Out::from(&mut width), Out::from(&mut height)),
            0
        );
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<WindowCommands>().queue,
                [
                    WindowCommand::SetMaximized {
                        id: PRIMARY_WINDOW_ID,
                        maximized: true
                    },
                    WindowCommand::SetMinSize {
                        id: PRIMARY_WINDOW_ID,
                        size: Some([640, 360])
                    },
                    WindowCommand::SetPosition {
                        id: PRIMARY_WINDOW_ID,
                        position: [-20, 48]
                    },
                    WindowCommand::SetMinSize {
                        id: PRIMARY_WINDOW_ID,
                        size: None
                    },
                ]
            );
            let state = world.resource::<WindowState>().clone();
            assert_eq!(world.resource::<Windows>().primary(), Some(&state));
        });
    })
    .expect("no world is bound");
}

#[test]
fn window_attention_queues_for_a_known_window_only() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_window_request_attention_by_id(PRIMARY_WINDOW_ID.value()),
            StatusCode::Ok
        );
        assert_eq!(acacia_window_request_attention_by_id(999), StatusCode::InvalidHandle);
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<WindowCommands>().queue,
                [WindowCommand::RequestAttention { id: PRIMARY_WINDOW_ID }]
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn dropped_files_count_and_copy_this_frames_paths() {
    let mut world = setup_world();
    let mut frames = WindowInputFrames::default();
    for path in ["/maps/harbour.map", "/maps/tiles"] {
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: WindowEventKind::FileDropped(path.to_owned()),
        });
    }
    world.insert_resource(frames);
    enter_world(&mut world, |_| {
        let id = PRIMARY_WINDOW_ID.value();
        let mut bytes = [0_u8; 17];

        assert_eq!(acacia_window_get_dropped_file_count_by_id(id), 2);
        assert_eq!(acacia_window_get_dropped_file_count_by_id(999), -1);
        // SAFETY: a null buffer with capacity zero is a length query.
        let required = unsafe { acacia_window_get_dropped_file_by_id(id, 0, std::ptr::null_mut(), 0) };
        assert_eq!(required, -17);
        // SAFETY: `bytes` holds `bytes.len()` writable bytes.
        let written = unsafe { acacia_window_get_dropped_file_by_id(id, 0, bytes.as_mut_ptr(), bytes.len() as i32) };
        assert_eq!(written, 17);
        assert_eq!(&bytes, b"/maps/harbour.map");
        // SAFETY: the out-of-range index is refused before `bytes` is written.
        let past = unsafe { acacia_window_get_dropped_file_by_id(id, 2, bytes.as_mut_ptr(), bytes.len() as i32) };
        assert_eq!(past, i32::MIN);
        assert_eq!(peek_last_error(), "dropped file index out of range");
        // SAFETY: the unknown window is refused before `bytes` is written.
        let gone = unsafe { acacia_window_get_dropped_file_by_id(999, 0, bytes.as_mut_ptr(), bytes.len() as i32) };
        assert_eq!(gone, i32::MIN);
    })
    .expect("no world is bound");
}

#[test]
fn window_geometry_refuses_bad_values_and_unknown_windows() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = PRIMARY_WINDOW_ID.value();
        let (mut width, mut height) = (7_i32, 7_i32);

        assert_eq!(
            acacia_window_set_min_size_by_id(id, 1, 0, 360),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "window size must be greater than zero");
        assert_eq!(
            acacia_window_set_min_size_by_id(id, 1, 640, -1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_window_set_min_size_by_id(id, 2, 640, 360),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "has min size must be 0 or 1");
        assert_eq!(acacia_window_set_maximized_by_id(id, 2), StatusCode::InvalidArgument);
        assert_eq!(acacia_window_set_position_by_id(999, 0, 0), StatusCode::InvalidHandle);
        assert_eq!(acacia_window_is_maximized_by_id(999), FFI_ERROR_BOOL);
        assert_eq!(
            acacia_window_get_min_size_by_id(999, Out::from(&mut width), Out::from(&mut height)),
            FFI_ERROR_BOOL
        );
        assert_eq!(
            acacia_window_get_position_by_id(id, Out::null(), Out::from(&mut height)),
            FFI_ERROR_BOOL
        );
        assert_eq!(peek_last_error(), "out_x: null pointer");
        assert_eq!(
            acacia_window_get_min_size_by_id(id, Out::from(&mut width), Out::null()),
            FFI_ERROR_BOOL
        );
        assert_eq!(peek_last_error(), "out_height: null pointer");
        assert_eq!((width, height), (7, 7));
        scope.with_mut(|world| assert!(world.resource::<WindowCommands>().queue.is_empty()));
    })
    .expect("no world is bound");
}

#[test]
fn window_create_allocates_id_lists_state_and_queues_create() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let title = b"Tool";
        let descriptor = FfiWindowDescriptor {
            width: 640,
            height: 480,
            resizable: 1,
            transparent: 1,
            decorations: 0,
            click_through: 1,
            fit_primary_monitor: 1,
            always_on_top: 1,
            mode: 0,
            present_mode: 2,
            cursor_visible: 1,
            cursor_lock_mode: 0,
            theme: 2,
        };
        let mut window_id = 0_u64;

        assert_eq!(create(title, &descriptor, Out::from(&mut window_id)), StatusCode::Ok);

        assert_ne!(window_id, PRIMARY_WINDOW_ID.value());
        assert_eq!(acacia_window_exists(window_id), 1);
        assert_eq!(acacia_window_count(), 2);
        assert_eq!(acacia_window_get_width_by_id(window_id), 640);
        assert_eq!(acacia_window_get_height_by_id(window_id), 480);
        scope.with_mut(|world| {
            let windows = world.resource::<Windows>();
            let created = windows.get(acacia_core::engine::window_id_from_raw(window_id)).unwrap();
            assert!(created.transparent);
            assert!(!created.decorations);
            assert!(created.click_through);
            assert!(created.fit_primary_monitor);
            assert!(created.always_on_top);
            assert_eq!(created.present_mode, PresentMode::Adaptive);
            assert_eq!(created.theme, WindowTheme::Dark);
        });

        // SAFETY: a null buffer with capacity zero is a count query.
        let required = unsafe { acacia_window_get_ids(std::ptr::null_mut(), 0) };
        assert_eq!(required, -2);
        let mut ids = [0_u64; 2];
        // SAFETY: `ids` holds `ids.len()` writable ids.
        let written = unsafe { acacia_window_get_ids(ids.as_mut_ptr(), ids.len() as i32) };
        assert_eq!(written, 2);
        assert_eq!(ids, [PRIMARY_WINDOW_ID.value(), window_id]);

        scope.with_mut(|world| {
            let commands = world.resource::<WindowCommands>();
            assert!(matches!(
                &commands.queue[0],
                WindowCommand::Create { id, descriptor }
                    if *id == acacia_core::engine::window_id_from_raw(window_id) && descriptor.title == "Tool"
            ));
        });
    })
    .expect("no world is bound");
}

#[test]
fn targeted_window_setters_update_target_state_and_queue_targeted_commands() {
    let mut world = setup_world();
    let primary = world.resource::<WindowState>().clone();
    world.insert_resource(Windows::from_primary(primary));
    let descriptor = WindowDescriptor {
        title: "Tool".to_string(),
        size: acacia_window::WindowSize::new(640, 480),
        ..WindowDescriptor::default()
    };
    let id = world.resource_mut::<Windows>().create(&descriptor);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_window_set_size_by_id(id.value(), 320, 200), StatusCode::Ok);
        assert_eq!(acacia_window_set_resizable_by_id(id.value(), 0), StatusCode::Ok);
        assert_eq!(acacia_window_request_close_by_id(id.value()), StatusCode::Ok);

        scope.with_mut(|world| {
            let windows = world.resource::<Windows>();
            let state = windows.get(id).unwrap();
            assert_eq!(state.width, 320);
            assert_eq!(state.height, 200);
            assert!(!state.resizable);
            assert!(state.close_requested);
        });
        scope.with_mut(|world| assert_eq!(world.resource::<WindowState>().title, "Initial"));

        scope.with_mut(|world| {
            let commands = world.resource::<WindowCommands>();
            assert!(matches!(
                commands.queue[0],
                WindowCommand::SetSize {
                    id: command_id,
                    width: 320,
                    height: 200
                } if command_id == id
            ));
            assert!(matches!(
                commands.queue[2],
                WindowCommand::RequestClose { id: command_id } if command_id == id
            ));
        });
    })
    .expect("no world is bound");
}

#[test]
fn invalid_window_values_return_errors() {
    assert_eq!(
        acacia_window_set_size_by_id(PRIMARY_WINDOW_ID.value(), 0, 1),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_window_set_mode_by_id(PRIMARY_WINDOW_ID.value(), 255),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_window_set_cursor_lock_mode_by_id(PRIMARY_WINDOW_ID.value(), 255),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: a null pointer with length zero is an empty title.
        unsafe { acacia_window_set_title_by_id(PRIMARY_WINDOW_ID.value(), std::ptr::null(), 0) },
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "window title must not be empty");
    let blank = b"   ";
    assert_eq!(
        // SAFETY: `blank` holds `blank.len()` readable bytes.
        unsafe { acacia_window_set_title_by_id(PRIMARY_WINDOW_ID.value(), blank.as_ptr(), blank.len() as i32) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the negative length is rejected before `blank` is read.
        unsafe { acacia_window_set_title_by_id(PRIMARY_WINDOW_ID.value(), blank.as_ptr(), -1) },
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "ptr: negative length -1");
    assert_eq!(
        // SAFETY: the null pointer is rejected before it is read.
        unsafe { acacia_window_set_title_by_id(PRIMARY_WINDOW_ID.value(), std::ptr::null(), 4) },
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "ptr: null pointer with length 4");
    let mut window_id = 0_u64;
    assert_eq!(
        create(blank, &tool_descriptor(), Out::from(&mut window_id)),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "window title must not be empty");
    let flat = FfiWindowDescriptor {
        height: 0,
        ..tool_descriptor()
    };
    assert_eq!(
        create(b"Tool", &flat, Out::from(&mut window_id)),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "window size must be greater than zero");
    assert_eq!(window_id, 0);
}

#[test]
fn window_buffers_name_rejected_arguments() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let mut bytes = [0_u8; 7];

        // A negative capacity still answers with the negated title length.
        assert_eq!(
            // SAFETY: the negative capacity is rejected before `bytes` is written.
            unsafe { acacia_window_get_title_by_id(PRIMARY_WINDOW_ID.value(), bytes.as_mut_ptr(), -1) },
            -7
        );
        assert_eq!(peek_last_error(), "out_buf: negative length -1");
        assert_eq!(bytes, [0; 7]);

        let mut ids = [0_u64; 1];
        assert_eq!(
            // SAFETY: the negative capacity is rejected before `ids` is written.
            unsafe { acacia_window_get_ids(ids.as_mut_ptr(), -1) },
            i32::MIN
        );
        assert_eq!(peek_last_error(), "out_ids: negative length -1");

        let descriptor = tool_descriptor();
        let mut window_id = 0_u64;
        assert_eq!(
            // SAFETY: the null title is rejected before it is read.
            unsafe { acacia_window_create(std::ptr::null(), 4, Some(&descriptor), Out::from(&mut window_id),) },
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "title_ptr: null pointer with length 4");
        scope.with_mut(|world| assert_eq!(world.resource::<WindowCommands>().queue.len(), 0));
    })
    .expect("no world is bound");
}

#[test]
fn window_create_names_a_null_argument() {
    let descriptor = tool_descriptor();
    let mut window_id = 0_u64;

    assert_eq!(create(b"Tool", &descriptor, Out::null()), StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_window_id: null pointer");
    assert_eq!(
        // SAFETY: `b"Tool"` spans the length passed with it.
        unsafe { acacia_window_create(b"Tool".as_ptr(), 4, None, Out::from(&mut window_id)) },
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "descriptor: null pointer");
}

/// The status `acacia_window_create` returns for a window titled `title`.
fn create(title: &[u8], descriptor: &FfiWindowDescriptor, out_window_id: Out<'_, u64>) -> StatusCode {
    // SAFETY: `title_ptr` and `title_len` describe the `title` slice.
    unsafe { acacia_window_create(title.as_ptr(), title.len() as i32, Some(descriptor), out_window_id) }
}

fn tool_descriptor() -> FfiWindowDescriptor {
    FfiWindowDescriptor {
        width: 320,
        height: 240,
        resizable: 1,
        transparent: 0,
        decorations: 1,
        click_through: 0,
        fit_primary_monitor: 0,
        always_on_top: 0,
        mode: 0,
        present_mode: 1,
        cursor_visible: 1,
        cursor_lock_mode: 0,
        theme: 0,
    }
}

mod clipboard;
mod file_dialog;
mod monitors;
mod pointer;
mod screen;
