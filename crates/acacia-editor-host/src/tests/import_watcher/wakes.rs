//! What an import watcher counts as work a tick has to move, and whom its
//! watch wakes.

use std::sync::{Arc, Mutex, mpsc};
use std::task::{Wake, Waker};

use super::*;

/// An open project with an assets folder, and its import watcher.
fn watched_project() -> (tempfile::TempDir, EditorSession, ImportWatcher) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(project.path().join("assets")).unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"wakes\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let (session, _) = EditorSession::open_project(project.path(), None).unwrap();
    let watcher = build_import_watcher(&session).expect("import watcher");
    (project, session, watcher)
}

/// Sends on a channel each time it is woken.
struct Told(Mutex<mpsc::Sender<()>>);

impl Wake for Told {
    fn wake(self: Arc<Self>) {
        let _ = self.0.lock().unwrap().send(());
    }
}

fn told() -> (Waker, mpsc::Receiver<()>) {
    let (sender, wakes) = mpsc::channel();
    (Waker::from(Arc::new(Told(Mutex::new(sender)))), wakes)
}

#[test]
fn a_watcher_with_nothing_to_import_has_no_work() {
    let (_project, _session, watcher) = watched_project();

    assert!(!watcher.has_work());
}

#[test]
fn a_source_waiting_for_the_worker_is_work() {
    let (_project, _session, mut watcher) = watched_project();

    watcher.pending_imports.note("assets/waiting.txt".into());

    assert!(watcher.has_work());
}

#[test]
fn a_rescan_that_waits_is_work() {
    let (_project, _session, mut watcher) = watched_project();

    watcher.reconciliation.request();

    assert!(watcher.has_work());
}

#[test]
fn a_dependency_index_being_read_again_is_work() {
    let (_project, _session, mut watcher) = watched_project();

    watcher.dependency_index_retry_in_flight = true;

    assert!(watcher.has_work());
}

#[test]
fn an_import_someone_asked_for_is_work_before_it_starts() {
    let (project, mut session, mut watcher) = watched_project();
    std::fs::write(project.path().join("assets/asked.txt"), b"asked").unwrap();

    watcher.request_import(&mut session, vec!["assets/asked.txt".into()], false);

    assert!(watcher.has_work());
}

#[test]
fn changes_kept_for_the_next_tick_are_work() {
    let (_project, _session, mut watcher) = watched_project();
    let imported = AssetEntry::new(
        AssetId::new().to_string(),
        "kept",
        "acacia.asset.text",
        "assets/kept.txt",
    )
    .with_import_action_sha256("one");

    watcher.handoff_changes = imported_asset_changes(&[], &[imported]);

    assert!(!watcher.handoff_changes.is_empty());
    assert!(watcher.has_work());
}

#[test]
fn a_build_that_holds_the_watcher_is_work_until_it_lets_go() {
    let (_project, _session, mut watcher) = watched_project();

    let handoff = watcher.build_handoff();
    assert!(watcher.has_work());

    drop(handoff);
    assert!(!watcher.has_work());
}

#[test]
fn an_import_under_way_is_work_until_a_tick_took_its_result() {
    let (project, mut session, mut watcher) = watched_project();
    std::fs::write(project.path().join("assets/late.txt"), b"hello").unwrap();

    let release = watcher.hold_test_import(&mut session, "assets/late.txt");
    assert!(watcher.has_work());

    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while watcher.has_work() {
        assert!(Instant::now() < deadline, "the import did not end");
        watcher.tick(&mut session);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_watch_a_rescan_put_in_place_wakes_the_waker_too() {
    let (project, mut session, mut watcher) = watched_project();
    let (waker, wakes) = told();
    watcher.set_waker(waker);

    crate::import_watcher::fixture::rescan(&mut watcher, &mut session);
    std::fs::write(project.path().join("assets/arrived.txt"), b"new").unwrap();

    wakes
        .recv_timeout(Duration::from_secs(30))
        .expect("no wake from the watch the rescan put in place");
}
