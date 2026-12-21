//! A file another program writes while Play runs reaches the running game: the
//! editor's watcher imports it again, and the game, a play child of its own, is
//! served the new import.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};
use std::time::{Duration, Instant};

use acacia_editor::play::ipc_backend::IpcPlayBackend;
use acacia_editor::recent::LauncherService;
use acacia_editor::session::{EditorSession, PlayFrame};
use acacia_editor::state::{NewNodeParent, NodeDimension};
use acacia_editor_host::editor_services::{EditorServiceInputs, EditorServices};
use acacia_editor_host::session_thread::{SessionHandle, SessionThread};
use acacia_editor_host::test_support::world_view::TestWorldView;

const MANIFEST: &str =
    "[project]\nname = \"play-imports\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-ui\"]\n";
const HUD: &str = "assets/ui/hud.html";
const ELEMENTS: [&str; 2] = ["first", "second"];
/// A child can take this long to start and load a project on a loaded machine.
const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

/// How often the session ticks in these tests: fast, so waiting out a few
/// dozen ticks stays short.
const TICK: Duration = Duration::from_millis(2);

/// Counts the times the session woke the frontend.
#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// Have the session tick for a frontend, and count the wakes it gets.
fn watched(handle: &SessionHandle) -> Arc<Wakes> {
    let wakes = Arc::new(Wakes::default());
    handle.run_frames(TICK, Waker::from(wakes.clone()));
    // Messages are served in order: once this answers, the thread ticks.
    handle.with_session(|_| ());
    wakes
}

/// Make the session `build` returns live, with the services a frontend uses.
fn live_session_of(
    build: impl FnOnce() -> EditorSession + Send + 'static,
) -> (SessionThread, acacia_console::LogCollectorSender) {
    let (logs, receiver) = acacia_console::LogCollector::channel();
    let thread = SessionThread::spawn_services(move || {
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(build())),
            managed_editor: std::rc::Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(acacia_editor_host::world_view::WorldViews {
                viewport: Box::new(TestWorldView::new(1, 1)),
                asset_preview: Box::new(TestWorldView::new(1, 1)),
                game_view: Box::new(TestWorldView::new(1, 1)),
                thumbnails: Box::new(TestWorldView::new(1, 1)),
            }),
            logs: receiver,
        })
        .map_err(Into::into)
    })
    .expect("spawn the live session thread");
    (thread, logs)
}

/// The staged child, because another step's build can replace the one in
/// `target/debug` mid-run.
fn play_child() -> PathBuf {
    let child = std::env::var_os("ACACIA_PLAY_CHILD_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/acacia-dev/play-child-fixture/debug/acacia-play-child")
        });
    assert!(child.is_file(), "stage the compiled play child at {child:?}");
    child
}

fn hud(element: &str) -> String {
    format!("<!doctype html><html><body><div id=\"{element}\">Score</div></body></html>")
}

/// Which of [`ELEMENTS`] the game's one canvas shows in `frame`.
fn shown(frame: &PlayFrame) -> Vec<&'static str> {
    let [canvas] = frame.ui_canvases.as_slice() else {
        return Vec::new();
    };
    let mut world = acacia_ecs::World::new();
    let canvas_entity = world.spawn();
    let mut mirrored = acacia_ui_mount::MountedUIInstance::mount(
        &mut world,
        canvas_entity,
        Arc::new(acacia_editor_test_support::ui_documents::document(
            "<!DOCTYPE html><html><body></body></html>",
        )),
        None,
    );
    acacia_ui_mount::snapshot::restore(&mut world, &mut mirrored, &canvas.presentation).unwrap();
    ELEMENTS
        .into_iter()
        .filter(|element| mirrored.element_handle(&world, element).is_some())
        .collect()
}

/// Step the paused game until its canvas shows `element` alone.
fn step_until_shown(handle: &SessionHandle, element: &'static str) {
    let deadline = Instant::now() + CHILD_TIMEOUT;
    loop {
        let (seen, console) = handle
            .with_session(|session| {
                session.step_play_mode(1).unwrap();
                let seen = shown(&session.play_frame().unwrap());
                let console: Vec<String> = session
                    .snapshot()
                    .console_entries
                    .iter()
                    .map(|entry| entry.message.clone())
                    .collect();
                (seen, console)
            })
            .unwrap();
        if seen == [element] {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the game never showed {element}, it shows {seen:?}: {console:#?}"
        );
        std::thread::sleep(TICK);
    }
}

/// A world whose one canvas shows the imported HUD.
fn bind_hud(session: &mut EditorSession) {
    let hud = session
        .assets()
        .iter()
        .find(|asset| asset.path == HUD)
        .unwrap_or_else(|| panic!("the project imported {HUD}"))
        .id
        .clone();
    let created = session.new_world_with_root(Some("assets/worlds/hud.acacia".into()), NodeDimension::D2);
    assert!(created.is_success(), "{}", created.message);
    let (created, canvas) =
        session.create_node_with_options(Some("Hud"), NewNodeParent::TopLevel, None, NodeDimension::D2);
    assert!(created.is_success(), "{}", created.message);
    let canvas = canvas.unwrap();
    let attached = session.attach_component_to_node(&canvas, "UICanvas");
    assert!(attached.is_success(), "{}", attached.message);
    let bound = session.set_node_component_field(&canvas, "UICanvas", "Document", &hud);
    assert!(bound.is_success(), "{}", bound.message);
}

#[test]
fn a_file_written_while_play_runs_reaches_the_running_game() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("play-imports");
    std::fs::create_dir_all(root.join("assets/ui")).unwrap();
    std::fs::write(root.join("acacia.toml"), MANIFEST).unwrap();
    acacia_gpu_test_support::play_project_on_linked_gpu(&root);
    std::fs::write(root.join(HUD), hud("first")).unwrap();
    let recents = temp.path().join("recent-projects.toml");
    let opened = root.clone();
    let (thread, _logs) = live_session_of(move || {
        let (_, session) = acacia_editor_host::project_init::open_project(&opened).unwrap();
        session.with_launcher(LauncherService::with_recents_path(recents))
    });
    let handle = thread.handle();
    let child = play_child();
    let paths = acacia_paths::AcaciaPaths::from_root(temp.path().join("editor-state"));
    handle
        .with_session(move |session| {
            bind_hud(session);
            session.set_user_paths(Some(paths));
            session
                .install_play_backend(IpcPlayBackend::spawn_with_timeout(&child, CHILD_TIMEOUT).unwrap())
                .unwrap();
            session.enter_play_mode().unwrap();
            session.pause_play_mode().unwrap();
        })
        .unwrap();
    let _wakes = watched(&handle);
    step_until_shown(&handle, "first");

    // Another program writes the file, as a text editor saves it.
    std::fs::write(root.join(HUD), hud("second")).unwrap();
    step_until_shown(&handle, "second");

    handle
        .with_session(|session| session.exit_play_mode().unwrap())
        .unwrap();
    thread.stop().unwrap();
}
