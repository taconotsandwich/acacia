use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use acacia_ecs::World;
use acacia_editor::recent::LauncherService;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor_host::session_thread::SessionThread;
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
