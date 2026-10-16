use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use acacia_app::FrameDemand;
use acacia_ecs::World;
use acacia_editor::dock::controller::DockState;
use acacia_editor::recent::LauncherService;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor_host::editor_services::{EditorServiceInputs, EditorServices};
use acacia_editor_host::render_coordinator::VisibleRenderers;
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_host::viewport_contract::ViewportRenderer;
use acacia_editor_ui::dock::EditorDock;
use acacia_window::{WindowCommand, WindowCommands, WindowDescriptor, WindowState, Windows};

use super::{open_floating_window, sync, DockWindows};

fn world_with_main_window(desktop_origin: Option<[i32; 2]>) -> World {
    let mut world = World::new();
    world.insert_resource(Windows::from_primary(WindowState {
        desktop_origin,
        scale_factor: 2.0,
        ..Default::default()
    }));
    world.insert_resource(WindowCommands::default());
    world
}

#[test]
fn a_floating_panel_opens_at_its_own_size_below_and_right_of_the_main_window() {
    let mut world = world_with_main_window(Some([100, 40]));

    let id = open_floating_window(&mut world, "Inspector");

    let state = world.resource::<Windows>().get(id).cloned().unwrap();
    assert_eq!(state.title, "Inspector");
    assert_eq!((state.width, state.height), (520, 620));
    // 72 logical pixels on each axis, at the main window's scale.
    assert_eq!(state.desktop_origin, Some([244, 184]));
    let descriptor = WindowDescriptor {
        title: "Inspector".into(),
        width: 520,
        height: 620,
        decorations: true,
        ..Default::default()
    };
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        vec![
            WindowCommand::Create { id, descriptor },
            WindowCommand::SetMinSize {
                id,
                size: Some([320, 240]),
            },
        ]
    );
}

#[test]
fn without_the_main_window_origin_the_platform_places_a_floating_panel() {
    let mut world = world_with_main_window(None);

    let id = open_floating_window(&mut world, "Graph");

    let windows = world.resource::<Windows>();
    assert_eq!(windows.get(id).unwrap().desktop_origin, None);
}

/// A frame with no dock request, no closed window and the dock area it had
/// leaves the session thread alone; a new dock area still reaches it.
#[test]
fn an_unchanged_frame_does_not_ask_the_session_for_the_dock() {
    let temp = tempfile::tempdir().unwrap();
    let recents = temp.path().join("recent-projects.toml");
    let thread = SessionThread::spawn_services(move || {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(
                EditorSession::default().with_launcher(LauncherService::with_recents_path(recents)),
            )),
            managed_editor: Default::default(),
            dock: DockState::new(),
            renderers: VisibleRenderers {
                viewport: ViewportRenderer::new(1, 1),
                asset_preview: ViewportRenderer::new(1, 1),
                game_view: ViewportRenderer::new(1, 1),
            },
            thumbnail_renderer: ViewportRenderer::new(1, 1),
            logs,
        })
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
    sync(&mut world);
    assert!(!world.resource::<EditorDock>().frames.is_empty());
    // The first sync solved the dock for its area, a change the next one
    // reads back.
    sync(&mut world);
    // Every round trip publishes the session snapshot.
    let asked = handle.version();

    sync(&mut world);
    assert_eq!(
        handle.version(),
        asked,
        "the frame asked the session for a dock nothing changed"
    );

    world
        .resource_mut::<EditorDock>()
        .bounds
        .insert(0, [0.0, 40.0, 1000.0, 680.0]);
    sync(&mut world);
    assert!(handle.version() > asked, "a new dock area reaches the dock");
    thread.stop().unwrap();
}

/// A long submitted command, such as an import, holds the session thread. The
/// dock syncs after it ran, and the frame drawn meanwhile does not wait for it.
#[test]
fn a_frame_does_not_wait_for_the_dock_while_a_submitted_command_runs() {
    let temp = tempfile::tempdir().unwrap();
    let recents = temp.path().join("recent-projects.toml");
    let thread = SessionThread::spawn(move || {
        EditorSession::default().with_launcher(LauncherService::with_recents_path(recents))
    })
    .unwrap();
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
