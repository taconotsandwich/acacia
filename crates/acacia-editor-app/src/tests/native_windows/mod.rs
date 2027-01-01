use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use acacia_app::FrameDemand;
use acacia_ecs::World;
use acacia_editor::dock::controller::DockState;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor_host::editor_services::{EditorServiceInputs, EditorServices};
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_ui::dock::EditorDock;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_window::engine::keep_logical_sizes;
use acacia_window::{WindowCommand, WindowCommands, WindowDescriptor, WindowState, Windows};

use super::{DockWindows, open_floating_window, sync};

use crate::test_driver as driver;

mod presentation;
mod tearoff;

#[test]
fn a_resized_window_reflows_its_panels_within_one_frame() {
    let (mut app, thread, entity) = driver::service_fixture();
    super::install(&mut app);
    settle_dock(&mut app.world, &thread.handle());
    driver::run_until_idle(&mut app);
    for scale in [1.0, 2.0] {
        let mut windows = app.world.resource_mut::<Windows>();
        let state = windows.primary_mut().unwrap();
        state.width = 1600;
        state.height = 1000;
        state.scale_factor = scale;
        *app.world.resource_mut::<WindowState>() = state.clone();
        let mut matched = None;
        for frame in 1..=driver::FRAME_CAP {
            driver::host_frame(&mut app);
            let store = app.world.resource::<acacia_ui_mount::UIDocumentStore>();
            let document = store.get(entity).unwrap();
            let area = document
                .layout_rect(
                    &app.world,
                    document
                        .resolve(&app.world, document.element_handle(&app.world, "dock-area").unwrap())
                        .unwrap(),
                )
                .unwrap();
            let panel = document
                .layout_rect(
                    &app.world,
                    document
                        .resolve(
                            &app.world,
                            document.element_handle(&app.world, "inspector-panel").unwrap(),
                        )
                        .unwrap(),
                )
                .unwrap();
            if (panel.x() + panel.width() - area.x() - area.width()).abs() < 0.5
                && (panel.y() + panel.height() - area.y() - area.height()).abs() < 0.5
            {
                matched = Some(frame);
                break;
            }
        }
        eprintln!("dock reflow at scale {scale}: {matched:?} frames");
        assert_eq!(matched, Some(1));
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn world_with_main_window(desktop_origin: Option<[i32; 2]>) -> World {
    let mut world = World::new();
    world.insert_resource(Windows::from_primary(WindowState {
        desktop_origin,
        scale_factor: 2.0,
        ..Default::default()
    }));
    world.insert_resource(WindowCommands::default());
    world.insert_resource(acacia_window::WindowCloseRequests::default());
    world
}

#[test]
fn a_floating_panel_opens_at_its_own_size_below_and_right_of_the_main_window() {
    let mut world = world_with_main_window(Some([100, 40]));

    let id = open_floating_window(&mut world, "Inspector", None, None);

    let state = world.resource::<Windows>().get(id).cloned().unwrap();
    assert_eq!(state.title, "Inspector");
    // 520 by 620 logical pixels, at the main window's scale, which the panel
    // is taken to have until its own window says otherwise.
    assert_eq!((state.width, state.height, state.scale_factor), (1040, 1240, 2.0));
    // 72 logical pixels on each axis, at the main window's scale.
    assert_eq!(state.desktop_origin, Some([244, 184]));
    let descriptor = WindowDescriptor {
        title: "Inspector".into(),
        size: acacia_window::WindowSize::new(1040, 1240),
        decorations: true,
        theme: acacia_window::WindowTheme::Dark,
        ..Default::default()
    };
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        vec![WindowCommand::Create { id, descriptor }]
    );
}

#[test]
fn a_floating_panels_minimum_size_follows_the_scale_of_its_own_window() {
    let mut world = world_with_main_window(Some([100, 40]));
    let id = open_floating_window(&mut world, "Inspector", None, None);
    world.resource_mut::<WindowCommands>().queue.clear();
    let min_size = |size| WindowCommand::SetMinSize { id, size: Some(size) };

    keep_logical_sizes(&mut world);
    // The panel is dragged to a monitor with another scale than the main
    // window's.
    world.resource_mut::<Windows>().get_mut(id).unwrap().scale_factor = 1.0;
    keep_logical_sizes(&mut world);

    // 320 by 240 logical pixels.
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [min_size([640, 480]), min_size([320, 240])]
    );
}

#[test]
fn without_the_main_window_origin_the_platform_places_a_floating_panel() {
    let mut world = world_with_main_window(None);

    let id = open_floating_window(&mut world, "Graph", None, None);

    let windows = world.resource::<Windows>();
    assert_eq!(windows.get(id).unwrap().desktop_origin, None);
}

#[test]
fn a_floating_panel_applies_declared_min_and_max_sizes() {
    let mut world = world_with_main_window(Some([100, 40]));

    let id = open_floating_window(
        &mut world,
        "Bounded",
        Some([420.0, 260.0]),
        Some([Some(640.0), Some(480.0)]),
    );

    let state = world.resource::<Windows>().get(id).cloned().unwrap();
    // Opening height 620 is clamped to max 480 -> at scale 2.0: 1040 x 960.
    assert_eq!((state.width, state.height), (1040, 960));
    world.resource_mut::<WindowCommands>().queue.clear();

    keep_logical_sizes(&mut world);
    world.resource_mut::<Windows>().get_mut(id).unwrap().scale_factor = 1.0;
    keep_logical_sizes(&mut world);

    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [
            WindowCommand::SetMinSize {
                id,
                size: Some([840, 520]),
            },
            WindowCommand::SetMaxSize {
                id,
                size: Some([1280, 960]),
            },
            WindowCommand::SetMinSize {
                id,
                size: Some([420, 260]),
            },
            WindowCommand::SetMaxSize {
                id,
                size: Some([640, 480]),
            },
        ]
    );
}

/// A frame with no dock request, no closed window and the dock area it had
/// leaves the session thread alone, including a size-only change.
#[test]
fn an_unchanged_frame_does_not_ask_the_session_for_the_dock() {
    crate::initialize_editor_registry();
    let thread = SessionThread::spawn_services(move || {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(EditorSession::default())),
            managed_editor: Default::default(),
            dock: DockState::new(),
            world_views: Some(acacia_editor_host::world_view::WorldViews {
                viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                thumbnails: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            }),
            logs,
        })
        .map_err(Into::into)
    })
    .unwrap();
    let handle = thread.handle();
    let mut world = world_with_main_window(None);
    world.insert_resource(handle.clone());
    world.insert_resource(FrameDemand::default());
    world.insert_resource(EditorDock::default());
    world.insert_resource(DockWindows::default());
    world
        .resource_mut::<EditorDock>()
        .bounds
        .insert(0, [0.0, 40.0, 1280.0, 680.0]);
    settle_dock(&mut world, &handle);
    assert!(!world.resource::<EditorDock>().frames.is_empty());
    // Every round trip publishes the session snapshot.
    let asked = handle.version();

    sync(&mut world);
    // Drain queued work before counting. This barrier publishes one
    // snapshot; a dock round trip would publish an additional one.
    handle.with_session(|_| ()).unwrap();
    assert_eq!(
        handle.version(),
        asked + 1,
        "the frame asked the session for a dock nothing changed"
    );

    world
        .resource_mut::<EditorDock>()
        .bounds
        .insert(0, [0.0, 40.0, 1000.0, 680.0]);
    sync(&mut world);
    handle.with_session(|_| ()).unwrap();
    assert_eq!(handle.version(), asked + 2, "a resize needs no session round trip");
    thread.stop().unwrap();
}

fn settle_dock(world: &mut World, handle: &acacia_editor_host::session_thread::SessionHandle) {
    for _ in 0..4 {
        sync(world);
        handle.with_session(|_| ()).unwrap();
    }
    sync(world);
    assert!(world.resource::<DockWindows>().pending.is_none());
}

/// A long submitted command, such as an import, holds the session thread. The
/// dock syncs after it ran, and the frame drawn meanwhile does not wait for it.
#[test]
fn a_frame_does_not_wait_for_the_dock_while_a_submitted_command_runs() {
    crate::initialize_editor_registry();
    let thread = SessionThread::spawn(EditorSession::default).unwrap();
    let handle = thread.handle();
    let (release, held) = mpsc::channel::<()>();
    let (entered, busy) = mpsc::channel();
    handle.submit(move |_| {
        entered.send(()).unwrap();
        let _ = held.recv();
        EditorCommandResult::no_op("Held.", "assets", Vec::new())
    });
    busy.recv().unwrap();
    let mut world = world_with_main_window(None);
    world.insert_resource(handle.clone());
    world.insert_resource(EditorDock::default());
    world.insert_resource(DockWindows::default());
    // A frame that waited for the session would wait for this release.
    let waited = Arc::new(AtomicBool::new(false));
    let (stop, stopped) = mpsc::channel::<()>();
    let watchdog = {
        let waited = waited.clone();
        std::thread::spawn(move || {
            if stopped.recv_timeout(Duration::from_secs(20)).is_err() {
                waited.store(true, Ordering::SeqCst);
            }
            let _ = release.send(());
        })
    };
    sync(&mut world);
    let held_frame = waited.load(Ordering::SeqCst);
    let _ = stop.send(());
    watchdog.join().unwrap();
    assert!(!held_frame, "the frame waited for the submitted command");
    handle.with_session(|_| ()).unwrap();
    assert!(!handle.submitting());
    thread.stop().unwrap();
}
