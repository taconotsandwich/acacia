//! A file another program writes while Play runs reaches the running game: the
//! editor's watcher imports it again, and the game, a play child of its own, is
//! served the new import.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_editor::play::ipc_backend::IpcPlayBackend;
use acacia_editor::session::PlayFrame;
use acacia_editor::state::{NewNodeParent, NodeDimension};

use super::*;

const MANIFEST: &str = "[project]\nname = \"play-imports\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-ui\"]\n";
const HUD: &str = "assets/ui/hud.html";
const ELEMENTS: [&str; 2] = ["first", "second"];
/// A child can take this long to start and load a project on a loaded machine.
const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

/// The staged child, because another step's build can replace the one in
/// `target/debug` mid-run.
fn play_child() -> PathBuf {
    let child = std::env::var_os("ACACIA_PLAY_CHILD_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/acacia-dev/play-child-fixture/debug/acacia-play-child")
        });
    assert!(
        child.is_file(),
        "stage the compiled play child at {child:?}"
    );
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
    let mut mirrored = acacia_ui::MountedUiInstance::new(
        Arc::new(acacia_editor_test_support::ui_documents::document(
            "<html><body></body></html>",
        )),
        None,
    );
    acacia_ui::snapshot::restore(&mut mirrored, &canvas.presentation).unwrap();
    ELEMENTS
        .into_iter()
        .filter(|element| mirrored.element_handle(element).is_some())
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
    let created =
        session.new_world_with_root(Some("assets/worlds/hud.acacia".into()), NodeDimension::D2);
    assert!(created.is_success(), "{}", created.message);
    let (created, canvas) = session.create_node_with_options(
        Some("Hud"),
        NewNodeParent::TopLevel,
        None,
        NodeDimension::D2,
    );
    assert!(created.is_success(), "{}", created.message);
    let canvas = canvas.unwrap();
    let attached = session.attach_component_to_node(&canvas, "UICanvas");
    assert!(attached.is_success(), "{}", attached.message);
    let bound = session.set_node_component_field(&canvas, "UICanvas", "Document", &hud);
    assert!(bound.is_success(), "{}", bound.message);
}

#[test]
fn a_file_written_while_play_runs_reaches_the_running_game() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("play-imports");
    std::fs::create_dir_all(root.join("assets/ui")).unwrap();
    std::fs::write(root.join("acacia.toml"), MANIFEST).unwrap();
    acacia_gpu_test_support::play_project_on_linked_gpu(&root);
    std::fs::write(root.join(HUD), hud("first")).unwrap();
    let recents = temp.path().join("recent-projects.toml");
    let opened = root.clone();
    let (thread, _logs) = live_session_of(move || {
        let (_, session) = crate::project_init::open_project(&opened).unwrap();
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
                .install_play_backend(
                    IpcPlayBackend::spawn_with_timeout(&child, CHILD_TIMEOUT).unwrap(),
                )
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
