use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::process::Stdio;
use std::time::{Duration, Instant};

use acacia_editor_protocol::editor_lock::{EditorLock, HostMode};
use acacia_editor_protocol::routes::api;

use super::*;
use crate::launcher::tests::launcher_in;
use acacia_project::toolchain::PROCESS_LOCAL_STARTUP_ENVIRONMENT;

fn isolated_session(temp: &tempfile::TempDir) -> EditorSession {
    crate::initialize_editor_registry();
    EditorSession::default().with_launcher(launcher_in(&temp.path().join("user")))
}

fn command_environment(command: &Command) -> BTreeMap<OsString, Option<OsString>> {
    command
        .get_envs()
        .map(|(key, value)| (key.to_os_string(), value.map(OsStr::to_os_string)))
        .collect()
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
    let coordinator = ProjectWindowCoordinator::new(PathBuf::from("unused"));
    coordinator.children.borrow_mut().push(child);

    let deadline = Instant::now() + Duration::from_secs(2);
    while !ready_path.is_file() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ready_path.is_file(), "child fixture did not become ready");
    assert_eq!(coordinator.reap_finished(), 0);
    assert_eq!(coordinator.children.borrow().len(), 1);

    std::fs::write(&release_path, []).expect("release child fixture");
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut reaped = 0;
    while reaped == 0 && Instant::now() < deadline {
        reaped = coordinator.reap_finished();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(reaped, 1);
    assert!(coordinator.children.borrow().is_empty());
}

#[test]
fn project_command_targets_the_bound_editor_and_selected_project() {
    let coordinator = ProjectWindowCoordinator::new(PathBuf::from("/opt/acacia/bin/acacia-editor-app"));
    let project = Path::new("/work/games/forest");

    let command = coordinator.command_for_project(project);
    let environment = command_environment(&command);

    assert_eq!(command.get_program(), OsStr::new("/opt/acacia/bin/acacia-editor-app"));
    assert_eq!(command.get_args().count(), 0);
    assert_eq!(
        environment.get(OsStr::new("ACACIA_EDITOR_PROJECT")),
        Some(&Some(project.as_os_str().to_os_string()))
    );
}

#[test]
fn project_command_does_not_forward_process_local_startup_modes() {
    let coordinator = ProjectWindowCoordinator::new(PathBuf::from("acacia-editor-app"));

    let command = coordinator.command_for_project(Path::new("/work/games/forest"));
    let environment = command_environment(&command);

    for key in PROCESS_LOCAL_STARTUP_ENVIRONMENT {
        assert_eq!(
            environment.get(OsStr::new(key)),
            Some(&None),
            "{key} must be removed from the child environment"
        );
    }
}

#[test]
fn project_command_inherits_the_graphics_backend_choice() {
    let coordinator = ProjectWindowCoordinator::new(PathBuf::from("acacia-editor-app"));

    let command = coordinator.command_for_project(Path::new("/work/games/forest"));

    // Neither set nor removed, so a sibling window opens on the backend the
    // launcher chose for the window that spawned it.
    assert_eq!(
        command_environment(&command).get(OsStr::new("ACACIA_GRAPHICS_BACKEND")),
        None
    );
}

#[test]
fn open_reports_project_validation_before_attempting_to_spawn() {
    let temp = tempfile::tempdir().expect("tempdir");
    let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
    let mut session = isolated_session(&temp);

    let error = coordinator
        .open(&mut session, &temp.path().join("missing-project"))
        .expect_err("invalid project must be rejected");

    assert!(matches!(error, ProjectWindowError::Project(_)));
}

#[test]
fn a_project_that_is_open_is_refused_before_an_editor_starts_on_it() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project = temp.path().join("open-project");
    EditorSession::create_project(&project, None).expect("create project");
    let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
    let mut session = isolated_session(&temp);
    let open = EditorLock::acquire(&project, HostMode::Live).expect("open the project");
    let named = format!("windowed editor with process id {}", std::process::id());

    let request = EditorHostRequest::new(api::LAUNCHER_EDITOR_START)
        .with_argument("path", project.join("acacia.toml").display().to_string().into());
    let refused = coordinator
        .open_route(&mut session, &request)
        .error
        .expect("the project is open");
    assert_eq!(refused.kind, EditorHostErrorKind::State);
    assert!(refused.message.contains(&named), "{}", refused.message);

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
    assert!(matches!(
        coordinator.open(&mut session, &project),
        Err(ProjectWindowError::Spawn(_))
    ));
    let recents = session.recent_projects();
    assert_eq!(recents.len(), 1, "a project is listed before its editor starts");
    assert_eq!(Path::new(&recents[0].path), project.canonicalize().unwrap());
}

#[test]
fn a_created_project_stays_when_its_editor_does_not_start() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project = temp.path().join("created-project");
    let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
    let mut session = isolated_session(&temp);

    let error = coordinator
        .create(&mut session, &project, "sample-core")
        .expect_err("missing editor executable must reject the spawn");

    let ProjectWindowError::Spawn(source) = error else {
        panic!("the created project must reach the spawn boundary: {error}");
    };
    assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
    assert!(project.join("acacia.toml").is_file());
    assert!(session.project_path().is_empty());

    let again = coordinator
        .create(&mut session, &project, "sample-core")
        .expect_err("the folder is taken");
    assert!(matches!(again, ProjectWindowError::Project(_)), "{again}");
}

#[test]
fn a_new_project_starts_from_the_template_it_was_given() {
    let temp = tempfile::tempdir().expect("tempdir");
    let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
    let mut session = isolated_session(&temp);

    let error = coordinator
        .create(&mut session, &temp.path().join("forest"), "no-such-template")
        .expect_err("the template does not exist");

    let ProjectWindowError::Project(error) = error else {
        panic!("the launcher refuses the template: {error}");
    };
    assert!(error.message.contains("no-such-template"), "{}", error.message);
    assert!(!temp.path().join("forest").exists());
}

#[test]
fn host_open_requires_the_canonical_path_argument() {
    let temp = tempfile::tempdir().expect("tempdir");
    let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
    let mut session = isolated_session(&temp);
    let request = EditorHostRequest::new(api::LAUNCHER_EDITOR_START);

    let response = coordinator.open_route(&mut session, &request);

    assert_eq!(
        response.error.as_ref().map(|error| &error.kind),
        Some(&EditorHostErrorKind::InvalidArguments)
    );
    assert!(response.value.is_none());
    assert!(session.project_path().is_empty());
}

#[test]
fn host_open_keeps_the_visible_session_on_its_current_project() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().canonicalize().expect("canonical tempdir");
    let current_project = root.join("current-project");
    let candidate_project = root.join("candidate-project");
    let (session, _) = EditorSession::create_project(&current_project, None).expect("create current project");
    let mut session = session.with_launcher(launcher_in(&temp.path().join("user")));
    EditorSession::create_project(&candidate_project, None).expect("create candidate project");
    let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
    let request = EditorHostRequest::new(api::LAUNCHER_EDITOR_START)
        .with_argument("path", candidate_project.display().to_string().into());

    let response = coordinator.open_route(&mut session, &request);

    assert_eq!(
        response.error.as_ref().map(|error| &error.kind),
        Some(&EditorHostErrorKind::IO)
    );
    assert_eq!(session.project_path(), current_project.to_string_lossy());
}

#[test]
fn open_recent_handles_missing_and_valid_projects_according_to_directory_status() {
    let temp = tempfile::tempdir().expect("tempdir");
    let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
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
