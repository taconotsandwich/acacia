use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use acacia_editor::session::EditorSession;
use acacia_editor_protocol::editor_lock::{EditorLock, HostMode};

use super::*;
use crate::launcher::tests::launcher_in;
use acacia_editor::project::RouteWorkerError;
use acacia_editor_protocol::routes::api;
use acacia_process_supervisor::write_executable;

fn isolated_session(temp: &tempfile::TempDir) -> EditorSession {
    crate::initialize_editor_registry();
    EditorSession::default().with_launcher(launcher_in(&temp.path().join("user")))
}

#[test]
fn project_window_child_process_fixture() {
    let Some(ready_path) = std::env::var_os("ACACIA_PROJECT_WINDOW_CHILD_READY") else {
        return;
    };
    let release_path =
        PathBuf::from(std::env::var_os("ACACIA_PROJECT_WINDOW_CHILD_RELEASE").expect("child release path"));
    std::fs::write(ready_path, []).expect("signal child ready");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !release_path.is_file() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn child_reaping_preserves_a_live_sibling_then_reaps_it_after_exit() {
    let temp = tempfile::tempdir().expect("tempdir");
    let ready_path = temp.path().join("ready");
    let release_path = temp.path().join("release");
    let child = Command::new(std::env::current_exe().expect("current test executable"))
        .arg("project_window_child_process_fixture")
        .env("ACACIA_PROJECT_WINDOW_CHILD_READY", &ready_path)
        .env("ACACIA_PROJECT_WINDOW_CHILD_RELEASE", &release_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn child fixture");
    let coordinator = ProjectWindowCoordinator::new(Ok(PathBuf::from("unused")));
    coordinator.watch_child("fixture".into(), child);

    let deadline = Instant::now() + Duration::from_secs(2);
    while !ready_path.is_file() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ready_path.is_file(), "child fixture did not become ready");
    assert_eq!(coordinator.reap_finished(), 0);
    assert_eq!(coordinator.active_count(), 1);

    std::fs::write(&release_path, []).expect("release child fixture");
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut reaped = 0;
    while reaped == 0 && Instant::now() < deadline {
        reaped = coordinator.reap_finished();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(reaped, 1);
    assert_eq!(coordinator.active_count(), 0);
}

#[test]
fn open_reports_project_validation_before_attempting_to_spawn() {
    let temp = tempfile::tempdir().expect("tempdir");
    let coordinator = ProjectWindowCoordinator::new(Ok(temp.path().join("missing-acacia")));

    let error = coordinator
        .open(&temp.path().join("missing-project"))
        .expect_err("invalid project must be rejected");

    assert!(matches!(error, ProjectWindowError::Project(_)));
}

#[test]
fn a_project_that_is_open_is_refused_before_an_editor_starts_on_it() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project = temp.path().join("open-project");
    EditorSession::create_project(&project, None).expect("create project");
    let coordinator = ProjectWindowCoordinator::new(Ok(temp.path().join("missing-acacia")));
    let mut session = isolated_session(&temp);
    let open = EditorLock::acquire(&project, HostMode::Live).expect("open the project");
    let named = format!("windowed editor with process id {}", std::process::id());

    let refused = coordinator
        .open(&acacia_project::manifest::find_project_manifest(std::path::Path::new(&project)).unwrap())
        .expect_err("the project is open");
    assert!(matches!(refused, ProjectWindowError::EditorLock(_)), "{refused}");
    assert!(refused.to_string().contains(&named), "{refused}");

    for (title, update) in [
        ("Open Project", coordinator.open_from_picker(&mut session, &project)),
        (
            "Open Recent Project",
            coordinator.open_recent(&mut session, &project, None),
        ),
    ] {
        let notice = update.notice.expect("the user is told");
        assert_eq!(notice.title, title);
        assert!(notice.message.contains(&named), "{}", notice.message);
        assert!(!update.refresh_recents);
    }
    assert!(session.recent_projects().is_empty());

    drop(open);
    assert!(matches!(coordinator.open(&project), Err(ProjectWindowError::Spawn(_))));
}

/// An `acacia` that logs the route and arguments of each call in `calls`, and
/// then does `more`.
#[cfg(unix)]
fn logging_acacia(folder: &Path, more: &str) -> (PathBuf, PathBuf) {
    let acacia = folder.join("acacia");
    let calls = folder.join("calls");
    let script = format!("#!/bin/sh\necho \"$2 $4\" >> '{}'\n{more}\n", calls.display());
    write_executable(&acacia, script.as_bytes()).unwrap();
    (acacia, calls)
}

/// Wait for the `acacia` processes the coordinator started to end.
fn finish_children(coordinator: &ProjectWindowCoordinator) {
    coordinator.wait_for_children();
}

#[cfg(unix)]
#[test]
fn a_new_project_is_created_by_the_launcher_and_then_opened_by_it() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project = temp.path().join("created-project");
    let (acacia, calls) = logging_acacia(temp.path(), "");
    let coordinator = ProjectWindowCoordinator::new(Ok(acacia));

    coordinator
        .create(&project, "sample-core")
        .expect("created and started");
    finish_children(&coordinator);

    let create = format!(
        "{} {}",
        api::LAUNCHER_PROJECTS_CREATE,
        serde_json::json!({"path": project.display().to_string(), "options": {"templateId": "sample-core"}})
    );
    let start = format!(
        "{} {}",
        api::LAUNCHER_EDITOR_START,
        serde_json::json!({"project": project.display().to_string()})
    );
    assert_eq!(
        std::fs::read_to_string(calls).unwrap().lines().collect::<Vec<_>>(),
        [create, start]
    );
}

#[cfg(unix)]
#[test]
fn a_project_the_launcher_refuses_to_create_is_not_opened() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (acacia, calls) = logging_acacia(
        temp.path(),
        "echo 'error: The template no-such-template does not exist.' >&2\nexit 1",
    );
    let coordinator = ProjectWindowCoordinator::new(Ok(acacia));

    let error = coordinator
        .create(&temp.path().join("forest"), "no-such-template")
        .expect_err("the template does not exist");

    let ProjectWindowError::Project(error) = error else {
        panic!("the launcher refuses the template: {error}");
    };
    assert_eq!(error.message, "The template no-such-template does not exist.");
    assert_eq!(
        std::fs::read_to_string(calls).unwrap().lines().count(),
        1,
        "no editor started"
    );
    assert_eq!(coordinator.active_count(), 0);
}

#[cfg(unix)]
#[test]
fn a_start_the_launcher_refuses_reaches_the_console_with_the_project_name() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (acacia, _) = logging_acacia(
        temp.path(),
        &format!(
            "case \"$2\" in {}) echo 'error: The editor package is missing.' >&2; exit 1;; esac",
            api::LAUNCHER_EDITOR_START
        ),
    );
    let coordinator = ProjectWindowCoordinator::new(Ok(acacia));
    coordinator
        .create(&temp.path().join("forest"), "sample-core")
        .expect("created and started");

    let deadline = Instant::now() + Duration::from_secs(30);
    let mut failures = Vec::new();
    while failures.is_empty() && Instant::now() < deadline {
        coordinator.reap_finished();
        failures = coordinator.take_start_failures();
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(
        failures,
        ["Could not start an editor on forest: The editor package is missing."]
    );
    assert_eq!(coordinator.active_count(), 0);
}

#[test]
fn without_the_command_line_no_window_opens_and_the_user_is_told_why() {
    let temp = tempfile::tempdir().expect("tempdir");
    let missing = RouteWorkerError::CliNotFound("could not find the `acacia` CLI".into());
    let coordinator = ProjectWindowCoordinator::new(Err(missing));

    let error = coordinator
        .create(&temp.path().join("forest"), "sample-core")
        .expect_err("there is no acacia to ask");

    let ProjectWindowError::Spawn(source) = error else {
        panic!("{error}");
    };
    assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
    assert!(
        source.to_string().contains("could not find the `acacia` CLI"),
        "{source}"
    );
}

#[test]
fn opening_a_project_leaves_the_session_on_the_one_it_has() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().canonicalize().expect("canonical tempdir");
    let current_project = root.join("current-project");
    let candidate_project = root.join("candidate-project");
    let (session, _) = EditorSession::create_project(&current_project, None).expect("create current project");
    let session = session.with_launcher(launcher_in(&temp.path().join("user")));
    EditorSession::create_project(&candidate_project, None).expect("create candidate project");
    let coordinator = ProjectWindowCoordinator::new(Ok(temp.path().join("missing-acacia")));

    let error = coordinator
        .open(&candidate_project)
        .expect_err("there is no editor to start");

    assert!(matches!(error, ProjectWindowError::Spawn(_)), "{error}");
    assert_eq!(session.project_path(), current_project.to_string_lossy());
}

#[test]
fn open_recent_handles_missing_and_valid_projects_according_to_directory_status() {
    let temp = tempfile::tempdir().expect("tempdir");
    let coordinator = ProjectWindowCoordinator::new(Ok(temp.path().join("missing-acacia")));
    let mut session = isolated_session(&temp);

    let missing = temp.path().join("missing-project");
    let missing_update = coordinator.open_recent(&mut session, &missing, None);
    let missing_notice = missing_update
        .notice
        .expect("missing recent project must show a notice");
    assert_eq!(missing_notice.title, "Open Recent Project");
    assert!(missing_notice.message.contains("no longer available"));
    assert!(missing_update.refresh_recents);

    let valid = temp.path().join("valid-project");
    acacia_project::scaffold::create_project(&valid, "valid", acacia_project::scaffold::ScaffoldOptions::default())
        .expect("scaffold recent project");
    let valid = valid.canonicalize().expect("canonical recent project path");
    let already_open = coordinator.open_recent(&mut session, &valid, Some(&valid));
    assert!(
        already_open.notice.is_none(),
        "{}",
        already_open
            .notice
            .as_ref()
            .map(|notice| notice.message.as_str())
            .unwrap_or("")
    );
    assert!(!already_open.refresh_recents);
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Project is already open."))
    );
}

#[cfg(unix)]
#[test]
fn a_failed_child_editor_start_wakes_an_idle_session_with_no_timer_due() {
    use crate::background_work::BackgroundWorkCoordinator;
    use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
    use crate::test_support::world_view::TestWorldView;
    use crate::thumbnails::ThumbnailCache;
    use acacia_console::LogCollector;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex, mpsc};
    use std::task::{Wake, Waker};

    struct Signal(Mutex<mpsc::Sender<()>>);
    impl Wake for Signal {
        fn wake(self: Arc<Self>) {
            let _ = self.0.lock().unwrap().send(());
        }
    }

    let temp = tempfile::tempdir().expect("tempdir");
    let (acacia, _) = logging_acacia(
        temp.path(),
        &format!(
            "case \"$2\" in {}) sleep 0.1; echo 'error: The editor package is missing.' >&2; exit 1;; esac",
            api::LAUNCHER_EDITOR_START
        ),
    );
    let coordinator = Rc::new(ProjectWindowCoordinator::new(Ok(acacia)));
    let mut session = isolated_session(&temp);
    let (_sender, receiver) = LogCollector::channel();
    let background = BackgroundWorkCoordinator::new(
        receiver,
        Some(Box::new(TestWorldView::new(1, 1))),
        &session,
        Rc::clone(&coordinator),
    );
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(TestWorldView::new(1, 1)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    let thumbnails = ThumbnailCache::new(|image| image);
    let (tx, rx) = mpsc::channel();
    background.set_waker(Waker::from(Arc::new(Signal(Mutex::new(tx)))));

    let now = Instant::now();
    background.tick(&mut session, &render, &thumbnails, now);
    assert_eq!(background.due(now), None);
    while rx.try_recv().is_ok() {}

    coordinator
        .create(&temp.path().join("forest"), "sample-core")
        .expect("created and started");
    assert_eq!(
        background.due(Instant::now()),
        None,
        "a starting child editor must not keep a polling tick due"
    );

    rx.recv_timeout(Duration::from_secs(3))
        .expect("ended child editor must wake the idle session");
    let now = Instant::now();
    background.tick(&mut session, &render, &thumbnails, now);
    assert_eq!(background.due(now), None);
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| { entry.message == "Could not start an editor on forest: The editor package is missing." }),
        "{:?}",
        session.snapshot().console_entries
    );
    background.shutdown();
}
