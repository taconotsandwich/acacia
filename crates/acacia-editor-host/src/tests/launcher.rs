use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::EditorHostRequest;
use acacia_editor_protocol::routes::api;
use acacia_process_supervisor::write_executable;

use super::*;

/// A launcher that keeps its recent projects in a file of its own, one folder to
/// a line with the one opened last first, as another program that shares the
/// user's files does. It answers at once.
#[derive(Clone, Debug)]
pub(crate) struct FileLauncher {
    file: PathBuf,
    read: Arc<Mutex<Option<Vec<RecentProjectEntry>>>>,
}

/// The launcher of a user whose folders are in `user_files`.
pub(crate) fn launcher_in(user_files: &Path) -> FileLauncher {
    std::fs::create_dir_all(user_files).unwrap();
    FileLauncher {
        file: user_files.join("recents"),
        read: Arc::default(),
    }
}

/// Make `projects` the ones opened last, as another program that shares the
/// files does.
pub(crate) fn list_as_recent(launcher: &FileLauncher, projects: &[&Path]) {
    let lines: Vec<String> = projects.iter().map(|path| path.display().to_string()).collect();
    std::fs::write(&launcher.file, lines.join("\n")).unwrap();
}

impl SessionLauncher for FileLauncher {
    fn recents_file(&self) -> PathBuf {
        self.file.clone()
    }

    fn request_recent_projects(&self) {
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        let recents = text
            .lines()
            .map(|path| RecentProjectEntry {
                name: Path::new(path).file_name().unwrap().to_string_lossy().into_owned(),
                path: path.to_owned(),
            })
            .collect();
        *self.read.lock().unwrap() = Some(recents);
    }

    fn take_recent_projects(&self) -> Option<Vec<RecentProjectEntry>> {
        self.read.lock().unwrap().take()
    }

    fn forget_recent_projects(&self, missing_only: bool) {
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        let kept: Vec<&str> = text
            .lines()
            .filter(|folder| missing_only && Path::new(folder).is_dir())
            .collect();
        std::fs::write(&self.file, kept.join("\n")).unwrap();
    }

    fn take_forget_error(&self) -> Option<EditorHostError> {
        None
    }
}

/// The recent projects `launcher` reads, once its thread has.
fn read_recents(launcher: &impl SessionLauncher) -> Vec<RecentProjectEntry> {
    launcher.request_recent_projects();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(recents) = launcher.take_recent_projects() {
            return recents;
        }
        assert!(Instant::now() < deadline, "the recent projects were never read");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// An `acacia` that is a shell script, in `folder`.
#[cfg(unix)]
fn fake_acacia(folder: &Path, script: &str) -> PathBuf {
    let acacia = folder.join("acacia");
    write_executable(&acacia, format!("#!/bin/sh\n{script}\n").as_bytes()).unwrap();
    acacia
}

#[cfg(unix)]
fn cli_launcher(folder: &Path, script: &str) -> CliLauncher {
    CliLauncher::new(
        fake_acacia(folder, script),
        &AcaciaPaths::from_root(folder.join("user")),
    )
}

#[cfg(unix)]
#[test]
fn the_recent_projects_are_those_the_launcher_answers_in_its_order() {
    let temp = tempfile::tempdir().unwrap();
    let forest = temp.path().join("forest");
    std::fs::create_dir(&forest).unwrap();
    let link = temp.path().join("link");
    std::os::unix::fs::symlink(&forest, &link).unwrap();
    let listed = serde_json::json!([
        {"path": link.display().to_string(), "name": "forest"},
        {"path": "/work/desert", "name": "desert"},
    ]);
    let launcher = cli_launcher(
        temp.path(),
        &format!(
            "[ \"$*\" = 'run {} --args {{\"recentOnly\":true}}' ] && echo '{listed}'",
            api::LAUNCHER_PROJECTS_LIST
        ),
    );

    let recents = read_recents(&launcher);

    assert_eq!(
        recents,
        [
            RecentProjectEntry {
                name: "forest".into(),
                path: forest.canonicalize().unwrap().display().to_string(),
            },
            RecentProjectEntry {
                name: "desert".into(),
                path: "/work/desert".into(),
            },
        ]
    );
    assert_eq!(
        launcher.recents_file(),
        AcaciaPaths::from_root(temp.path().join("user")).launcher_state_file()
    );
}

#[cfg(unix)]
#[test]
fn a_read_that_fails_leaves_the_session_the_list_it_has() {
    let temp = tempfile::tempdir().unwrap();

    for script in ["echo 'error: no list' >&2; exit 1", "echo 'not json'"] {
        let launcher = cli_launcher(temp.path(), script);
        launcher.request_recent_projects();
        let deadline = Instant::now() + Duration::from_secs(30);
        while launcher.work().reading {
            assert!(Instant::now() < deadline, "the read never ended: {script}");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(launcher.take_recent_projects(), None, "{script}");
    }
}

#[cfg(unix)]
#[test]
fn forgetting_is_one_route_run_for_all_or_for_the_missing_only() {
    let temp = tempfile::tempdir().unwrap();
    let log = temp.path().join("calls");
    let launcher = cli_launcher(temp.path(), &format!("echo \"$1 $2 $3 $4\" >> '{}'", log.display()));

    launcher.forget_recent_projects(true);
    launcher.forget_recent_projects(false);

    let deadline = Instant::now() + Duration::from_secs(30);
    let calls = loop {
        let calls = std::fs::read_to_string(&log).unwrap_or_default();
        if calls.lines().count() == 2 || Instant::now() > deadline {
            break calls;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let route = api::LAUNCHER_PROJECTS_CLEAR_RECENT;
    let mut calls: Vec<_> = calls.lines().collect();
    calls.sort_unstable();
    assert_eq!(
        calls,
        [
            format!("run {route} --args {{\"missingOnly\":false}}"),
            format!("run {route} --args {{\"missingOnly\":true}}")
        ]
    );
    assert!(launcher.take_forget_error().is_none());
}

#[cfg(unix)]
#[test]
fn a_forgetting_the_launcher_refuses_is_an_error_to_take() {
    let temp = tempfile::tempdir().unwrap();
    let launcher = cli_launcher(temp.path(), "echo 'error: the state is unreadable' >&2; exit 1");

    launcher.forget_recent_projects(false);

    let deadline = Instant::now() + Duration::from_secs(30);
    let error = loop {
        if let Some(error) = launcher.take_forget_error() {
            break error;
        }
        assert!(Instant::now() < deadline, "the failure never came");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(error.kind, EditorHostErrorKind::Project);
    assert_eq!(error.message, "the state is unreadable");
}

#[cfg(unix)]
#[test]
fn a_read_asked_for_during_a_read_is_followed_by_one_more() {
    let temp = tempfile::tempdir().unwrap();
    let log = temp.path().join("reads");
    let launcher = cli_launcher(
        temp.path(),
        &format!("echo x >> '{}'\nsleep 0.3\necho '[]'", log.display()),
    );

    launcher.request_recent_projects();
    launcher.request_recent_projects();
    launcher.request_recent_projects();

    let deadline = Instant::now() + Duration::from_secs(30);
    while std::fs::read_to_string(&log).unwrap_or_default().lines().count() < 2 {
        assert!(Instant::now() < deadline, "the second read never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 2);
}

#[test]
fn a_program_that_cannot_run_says_so() {
    let error = run_route(
        Path::new("/no/such/acacia"),
        api::LAUNCHER_PROJECTS_LIST,
        &serde_json::json!({}),
    )
    .unwrap_err();

    assert_eq!(error.kind, EditorHostErrorKind::ExternalTool);
    assert!(error.message.contains("/no/such/acacia"), "{}", error.message);
}

#[test]
fn an_editor_starts_through_the_launcher_route_with_its_project() {
    let command = start_editor_command(Path::new("/opt/acacia/bin/acacia"), Path::new("/work/forest"));

    assert_eq!(command.get_program(), "/opt/acacia/bin/acacia");
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [
            "run",
            api::LAUNCHER_EDITOR_START,
            "--args",
            r#"{"project":"/work/forest"}"#
        ]
    );
}

/// The editor serves no Launcher route: its host does not run one, and none is
/// listed among the routes it serves.
#[test]
fn no_launcher_route_is_served_in_the_editor() {
    crate::initialize_editor_registry();
    let launcher_routes: Vec<_> = acacia_editor_protocol::routes::route_specs()
        .filter(|spec| matches!(spec.route, acacia_editor_protocol::routes::Route::Launcher(_)))
        .collect();
    assert!(!launcher_routes.is_empty());
    let mut session = EditorSession::new();

    for spec in launcher_routes {
        assert!(!EditorHost::serves(spec), "{}", spec.api);
        let answer = EditorHost::new().dispatch(&mut session, EditorHostRequest::new(spec.api));
        assert!(answer.error.is_some(), "{}", spec.api);
    }
}

/// Only a program's own start finds the user's launcher. Everything else
/// is handed one, so no test reads or writes the user's projects.
#[test]
fn only_the_programs_reach_the_launcher_of_the_user() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let discoveries = [concat!("Launcher", "Store::discover(")];
    let programs = ["acacia-cli/src/main.rs", "acacia-launcher-app/src/lib.rs"];
    let dock_call = concat!("create", "_dock(");
    let dock_definition = concat!("fn create", "_dock(");
    let mut violations = Vec::new();

    for path in rust_sources(crates) {
        let source = std::fs::read_to_string(&path).unwrap();
        let relative = path.strip_prefix(crates).unwrap();
        let finds_the_launcher = discoveries.iter().any(|discovery| source.contains(discovery));
        if finds_the_launcher && !programs.iter().any(|program| relative == Path::new(program)) {
            violations.push(format!("{} finds the user's launcher", relative.display()));
        }
        let dock_calls = source.matches(dock_call).count() - source.matches(dock_definition).count();
        if dock_calls > 0 && relative != Path::new("acacia-editor-app/src/services.rs") {
            violations.push(format!(
                "{} builds the editor's dock from the user's folders",
                relative.display()
            ));
        }
    }

    assert!(violations.is_empty(), "{violations:#?}");
}

fn rust_sources(root: &Path) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy();
            if path.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    pending.push(path);
                }
            } else if name.ends_with(".rs") {
                sources.push(path);
            }
        }
    }
    sources
}

#[cfg(unix)]
#[test]
fn a_route_that_does_not_finish_is_ended_at_its_deadline() {
    let folder = tempfile::tempdir().unwrap();
    let acacia = fake_acacia(folder.path(), "sleep 60");
    let started = Instant::now();

    let error = run_route_within(
        &acacia,
        api::LAUNCHER_PROJECTS_LIST,
        &serde_json::json!({}),
        Duration::from_millis(300),
    )
    .unwrap_err();

    assert!(started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
    assert_eq!(error.kind, EditorHostErrorKind::Project);
    assert!(error.message.contains("did not finish"), "{}", error.message);
}

#[cfg(unix)]
#[test]
fn cli_launcher_wakes_its_waker_when_a_read_or_forgetting_failure_finishes() {
    use std::sync::mpsc;
    use std::task::{Wake, Waker};
    struct Signal(Mutex<mpsc::Sender<()>>);
    impl Wake for Signal {
        fn wake(self: Arc<Self>) {
            let _ = self.0.lock().unwrap().send(());
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let forest = temp.path().join("forest");
    std::fs::create_dir(&forest).unwrap();
    let listed = serde_json::json!([{"path": forest.display().to_string(), "name": "forest"}]);
    let launcher = cli_launcher(
        temp.path(),
        &format!(
            "case \"$2\" in {}) echo '{listed}';; {}) echo 'error: locked' >&2; exit 1;; esac",
            api::LAUNCHER_PROJECTS_LIST,
            api::LAUNCHER_PROJECTS_CLEAR_RECENT
        ),
    );
    let (tx, rx) = mpsc::channel();
    launcher.set_waker(Waker::from(Arc::new(Signal(Mutex::new(tx)))));

    launcher.request_recent_projects();
    rx.recv_timeout(Duration::from_secs(10))
        .expect("read completion must wake the session");
    assert_eq!(launcher.take_recent_projects().unwrap().len(), 1);

    launcher.forget_recent_projects(false);
    rx.recv_timeout(Duration::from_secs(10))
        .expect("forget failure must wake the session");
    assert_eq!(launcher.take_forget_error().unwrap().message, "locked");
}
