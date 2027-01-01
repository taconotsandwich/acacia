use acacia_app::{PresentMode, WindowMode};
use acacia_core::{CursorLockMode, Vector2, Vector2Int};
use acacia_script_host::test_harness::ScriptHarness;
use acacia_window::{
    PointerCapabilities, WindowCommand, WindowCommands, WindowDescriptor, WindowError, WindowEvent, WindowEventKind,
    WindowId, WindowInputFrames, WindowState, WindowTheme, Windows,
};

use super::*;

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

fn main_window_state() -> WindowState {
    WindowState {
        title: "Harbour".to_string(),
        width: 1280,
        height: 640,
        scale_factor: 2.0,
        focused: true,
        minimized: false,
        presentation_wait_seconds: 0.25,
        fullscreen: WindowMode::Borderless,
        resizable: false,
        present_mode: PresentMode::Mailbox,
        cursor_visible: false,
        cursor_grab: CursorLockMode::Confined,
        theme: WindowTheme::Dark,
        ..WindowState::default()
    }
}

fn harness_with(capabilities: PointerCapabilities) -> (ScriptHarness, acacia_ecs::Entity) {
    let mut harness = ScriptHarness::new();
    let state = main_window_state();
    harness.insert_resource(Windows::from_primary(state.clone()));
    harness.insert_resource(state);
    harness.insert_resource(WindowCommands::default());
    harness.insert_resource(capabilities);
    let node = harness.spawn();
    (harness, node)
}

fn harness() -> (ScriptHarness, acacia_ecs::Entity) {
    harness_with(every_pointer_capability())
}

fn queued(ctx: &ScriptCtx<'_>) -> Vec<WindowCommand> {
    ctx.resource::<WindowCommands>().unwrap().queue.clone()
}

#[test]
fn the_main_window_reads_the_primary_windows_state() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let main = Window::main();

        assert_eq!(main.id(), WindowId::PRIMARY);
        assert!(main.is_primary());
        assert_eq!(main.title(ctx).as_deref(), Some("Harbour"));
        assert_eq!(main.size(ctx), Some(Vector2Int::new(1280, 640)));
        assert_eq!(main.width(ctx), Some(1280));
        assert_eq!(main.height(ctx), Some(640));
        assert_eq!(main.logical_size(ctx), Some(Vector2::new(640.0, 320.0)));
        assert_eq!(main.aspect_ratio(ctx), Some(2.0));
        assert_eq!(main.scale_factor(ctx), Some(2.0));
        assert_eq!(main.focused(ctx), Some(true));
        assert_eq!(main.minimized(ctx), Some(false));
        assert_eq!(main.presentation_wait_seconds(ctx), Some(0.25));
        assert_eq!(main.close_requested(ctx), Some(false));
        assert_eq!(main.resized_this_frame(ctx), Some(false));
        assert_eq!(main.mode(ctx), Some(WindowMode::Borderless));
        assert_eq!(main.resizable(ctx), Some(false));
        assert_eq!(main.present_mode(ctx), Some(PresentMode::Mailbox));
        assert_eq!(main.cursor_visible(ctx), Some(false));
        assert_eq!(main.cursor_lock_mode(ctx), Some(CursorLockMode::Confined));
        assert_eq!(main.theme(ctx), Some(WindowTheme::Dark));
    });
}

#[test]
fn writes_to_the_main_window_show_in_its_reads_and_queue_for_the_platform() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let main = Window::main();

        main.set_title(ctx, "Lighthouse").unwrap();
        main.set_size(ctx, Vector2Int::new(800, 600)).unwrap();
        main.set_mode(ctx, WindowMode::Windowed).unwrap();
        main.set_resizable(ctx, true).unwrap();
        main.set_present_mode(ctx, PresentMode::Adaptive).unwrap();
        main.set_theme(ctx, WindowTheme::Light).unwrap();
        main.request_close(ctx).unwrap();

        assert_eq!(main.title(ctx).as_deref(), Some("Lighthouse"));
        assert_eq!(main.size(ctx), Some(Vector2Int::new(800, 600)));
        assert_eq!(main.resized_this_frame(ctx), Some(true));
        assert_eq!(main.mode(ctx), Some(WindowMode::Windowed));
        assert_eq!(main.resizable(ctx), Some(true));
        assert_eq!(main.present_mode(ctx), Some(PresentMode::Adaptive));
        assert_eq!(main.theme(ctx), Some(WindowTheme::Light));
        assert_eq!(main.close_requested(ctx), Some(true));
        let state = ctx.resource::<WindowState>().unwrap().clone();
        assert_eq!(state.title, "Lighthouse");
        assert_eq!(state.present_mode, PresentMode::Adaptive);
        assert_eq!(ctx.resource::<Windows>().unwrap().primary(), Some(&state));
        let id = WindowId::PRIMARY;
        assert_eq!(
            queued(ctx),
            [
                WindowCommand::SetTitle {
                    id,
                    title: "Lighthouse".to_string()
                },
                WindowCommand::SetSize {
                    id,
                    width: 800,
                    height: 600
                },
                WindowCommand::SetFullscreen {
                    id,
                    mode: WindowMode::Windowed
                },
                WindowCommand::SetResizable { id, resizable: true },
                WindowCommand::SetPresentMode {
                    id,
                    mode: PresentMode::Adaptive
                },
                WindowCommand::SetTheme {
                    id,
                    theme: WindowTheme::Light
                },
                WindowCommand::RequestClose { id },
            ]
        );
    });
}

#[test]
fn asking_for_attention_queues_it_for_the_platform() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        Window::main().request_attention(ctx).unwrap();
        assert_eq!(queued(ctx), [WindowCommand::RequestAttention { id: WindowId::PRIMARY }]);
    });
}

#[test]
fn dropped_files_read_what_the_platform_dropped_this_frame() {
    let (mut harness, node) = harness();
    let mut frames = WindowInputFrames::default();
    frames.ingest(&WindowEvent {
        id: WindowId::PRIMARY,
        kind: WindowEventKind::FileDropped("/maps/harbour.map".to_owned()),
    });
    harness.insert_resource(frames);
    harness.ctx(node, |ctx| {
        assert_eq!(
            Window::main().dropped_files(ctx),
            Some(vec!["/maps/harbour.map".to_owned()])
        );
        assert_eq!(Window::try_get(ctx, WindowId(3)), None);
    });
}

#[test]
fn the_windows_geometry_reads_and_writes_like_the_c_abi() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let main = Window::main();

        assert_eq!(main.maximized(ctx), Some(false));
        assert_eq!(main.min_size(ctx), None);
        assert_eq!(main.position(ctx), None);

        main.set_maximized(ctx, true).unwrap();
        main.set_min_size(ctx, Some(Vector2Int::new(640, 360))).unwrap();
        main.set_position(ctx, Vector2Int::new(-20, 48)).unwrap();
        assert_eq!(
            main.set_min_size(ctx, Some(Vector2Int::new(640, 0))),
            Err(WindowError::EmptySize)
        );

        assert_eq!(main.maximized(ctx), Some(true));
        assert_eq!(main.min_size(ctx), Some(Vector2Int::new(640, 360)));
        assert_eq!(main.position(ctx), Some(Vector2Int::new(-20, 48)));
        main.set_min_size(ctx, None).unwrap();
        assert_eq!(main.min_size(ctx), None);
        let id = WindowId::PRIMARY;
        assert_eq!(
            queued(ctx),
            [
                WindowCommand::SetMaximized { id, maximized: true },
                WindowCommand::SetMinSize {
                    id,
                    size: Some([640, 360])
                },
                WindowCommand::SetPosition {
                    id,
                    position: [-20, 48]
                },
                WindowCommand::SetMinSize { id, size: None },
            ]
        );
    });
}

#[test]
fn setting_one_side_keeps_the_other() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let main = Window::main();

        main.set_width(ctx, 1600).unwrap();
        assert_eq!(main.size(ctx), Some(Vector2Int::new(1600, 640)));
        main.set_height(ctx, 900).unwrap();
        assert_eq!(main.size(ctx), Some(Vector2Int::new(1600, 900)));
    });
}

#[test]
fn cursor_writes_queue_and_read_what_the_platform_last_applied() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let main = Window::main();

        main.set_cursor_visible(ctx, true).unwrap();
        main.set_cursor_lock_mode(ctx, CursorLockMode::Locked).unwrap();

        assert_eq!(main.cursor_visible(ctx), Some(false));
        assert_eq!(main.cursor_lock_mode(ctx), Some(CursorLockMode::Confined));
        let id = WindowId::PRIMARY;
        assert_eq!(
            queued(ctx),
            [
                WindowCommand::SetCursorVisible { id, visible: true },
                WindowCommand::SetCursorGrab {
                    id,
                    mode: CursorLockMode::Locked
                },
            ]
        );
    });
}

#[test]
fn a_refused_write_changes_nothing() {
    let (mut harness, node) = harness_with(PointerCapabilities::default());
    harness.ctx(node, |ctx| {
        let main = Window::main();

        assert_eq!(main.set_title(ctx, "  "), Err(WindowError::EmptyTitle));
        assert_eq!(main.set_size(ctx, Vector2Int::new(0, 600)), Err(WindowError::EmptySize));
        assert_eq!(
            main.set_size(ctx, Vector2Int::new(800, -600)),
            Err(WindowError::EmptySize)
        );
        assert_eq!(main.set_height(ctx, 0), Err(WindowError::EmptySize));
        assert!(matches!(
            main.set_cursor_visible(ctx, false),
            Err(WindowError::UnsupportedPointer(_))
        ));
        main.set_cursor_lock_mode(ctx, CursorLockMode::Locked).unwrap();

        assert_eq!(main.title(ctx).as_deref(), Some("Harbour"));
        assert_eq!(main.size(ctx), Some(Vector2Int::new(1280, 640)));
        assert_eq!(
            queued(ctx),
            [WindowCommand::SetCursorGrab {
                id: WindowId::PRIMARY,
                mode: CursorLockMode::Locked
            }]
        );
    });
}

#[test]
fn a_created_window_is_listed_at_once_and_queued_for_the_platform() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let descriptor = WindowDescriptor {
            title: "Map".to_string(),
            width: 400,
            height: 300,
            present_mode: PresentMode::Off,
            theme: WindowTheme::Dark,
            ..WindowDescriptor::default()
        };

        let map = Window::create(ctx, &descriptor).unwrap();

        assert!(!map.is_primary());
        assert_eq!(Window::try_get(ctx, map.id()), Some(map));
        assert_eq!(Window::all(ctx), [Window::main(), map]);
        assert_eq!(map.title(ctx).as_deref(), Some("Map"));
        assert_eq!(map.size(ctx), Some(Vector2Int::new(400, 300)));
        assert_eq!(map.present_mode(ctx), Some(PresentMode::Off));
        assert_eq!(map.theme(ctx), Some(WindowTheme::Dark));
        assert_eq!(
            queued(ctx),
            [WindowCommand::Create {
                id: map.id(),
                descriptor
            }]
        );
    });
}

#[test]
fn a_write_to_another_window_leaves_the_main_window_alone() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let map = Window::create(ctx, &WindowDescriptor::default()).unwrap();

        map.set_title(ctx, "Map").unwrap();

        assert_eq!(map.title(ctx).as_deref(), Some("Map"));
        assert_eq!(Window::main().title(ctx).as_deref(), Some("Harbour"));
        assert_eq!(ctx.resource::<WindowState>().unwrap().title, "Harbour");
    });
}

#[test]
fn a_closed_window_reads_nothing_and_refuses_writes() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let map = Window::create(ctx, &WindowDescriptor::default()).unwrap();
        ctx.resource_mut::<Windows>().unwrap().remove(map.id());

        assert_eq!(Window::try_get(ctx, map.id()), None);
        assert_eq!(map.title(ctx), None);
        assert_eq!(map.set_title(ctx, "Map"), Err(WindowError::UnknownWindow(map.id())));
    });
}

#[test]
fn creating_a_window_is_checked_like_the_c_abi_create() {
    let (mut harness, node) = harness_with(PointerCapabilities::default());
    harness.ctx(node, |ctx| {
        let blank = WindowDescriptor {
            title: " ".to_string(),
            ..WindowDescriptor::default()
        };
        let empty = WindowDescriptor {
            width: 0,
            ..WindowDescriptor::default()
        };
        let hidden_cursor = WindowDescriptor {
            cursor_visible: false,
            ..WindowDescriptor::default()
        };

        assert_eq!(Window::create(ctx, &blank), Err(WindowError::EmptyTitle));
        assert_eq!(Window::create(ctx, &empty), Err(WindowError::EmptySize));
        assert!(matches!(
            Window::create(ctx, &hidden_cursor),
            Err(WindowError::UnsupportedPointer(_))
        ));
        assert_eq!(Window::all(ctx), [Window::main()]);
        assert!(queued(ctx).is_empty());
    });
}

#[test]
fn without_window_resources_the_main_window_reads_its_defaults_and_refuses_writes() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.ctx(node, |ctx| {
        let main = Window::main();

        assert_eq!(main.title(ctx), Some(WindowState::default().title));
        assert_eq!(Window::try_get(ctx, WindowId(3)), None);
        assert_eq!(Window::all(ctx), [main]);
        assert_eq!(
            main.set_title(ctx, "Harbour"),
            Err(WindowError::MissingResource("Windows"))
        );
        assert_eq!(
            Window::create(ctx, &WindowDescriptor::default()),
            Err(WindowError::MissingResource("WindowCommands"))
        );
    });
}
