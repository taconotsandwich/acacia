use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use acacia_editor::host::LauncherProjectCommand;
use acacia_editor::recent::{LauncherProjectResult, LauncherServiceError};
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{
    routes::LauncherRoute, EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
};

const PROCESS_LOCAL_STARTUP_ENVIRONMENT: [&str; 4] = [
    "ACACIA_EDITOR_SHELL_SERVE",
    "ACACIA_EDITOR_SHELL_CLOSE_PROBE",
    "ACACIA_EDITOR_SHELL_SMOKE",
    "ACACIA_EDITOR_WORLD_FILE",
];

/// Owns the process policy for opening a project in a separate editor window.
///
/// The current editor remains a single-project session. Opening or creating a
/// different project therefore launches a clean child process instead of
/// replacing the current session's world, render state, or action closures.
#[derive(Debug)]
pub(super) struct ProjectWindowCoordinator {
    editor_executable: PathBuf,
    children: RefCell<Vec<Child>>,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ProjectWindowError {
    #[error("project validation or scaffolding failed: {0}")]
    Project(#[source] Box<LauncherServiceError>),
    #[error("the project was prepared but its editor window could not start: {source}")]
    Spawn {
        result: LauncherProjectResult,
        #[source]
        source: std::io::Error,
    },
}

impl ProjectWindowCoordinator {
    fn new(editor_executable: PathBuf) -> Self {
        Self {
            editor_executable,
            children: RefCell::new(Vec::new()),
        }
    }

    /// Bind child-window launches to the exact editor executable that owns the
    /// composition root. A macOS app-bundle run resolves to the binary inside
    /// the bundle, which is also the correct target for a sibling window.
    pub(super) fn from_current_process() -> std::io::Result<Self> {
        Ok(Self::new(std::env::current_exe()?))
    }

    /// Validate and record an existing project before launching its editor.
    /// The supplied session remains loaded with its current project.
    pub(super) fn open(
        &self,
        session: &EditorSession,
        project_root: &Path,
    ) -> Result<LauncherProjectResult, ProjectWindowError> {
        let result = session
            .open_project_for_new_window(project_root)
            .map_err(|error| ProjectWindowError::Project(Box::new(error)))?;
        self.spawn_prepared_project(result, project_root)
    }

    /// Validate, scaffold, and record a project before launching its editor.
    /// The supplied session remains loaded with its current project.
    pub(super) fn create(
        &self,
        session: &EditorSession,
        project_root: &Path,
        template_id: Option<String>,
    ) -> Result<LauncherProjectResult, ProjectWindowError> {
        let result = session
            .create_project_for_new_window(project_root, template_id)
            .map_err(|error| ProjectWindowError::Project(Box::new(error)))?;
        self.spawn_prepared_project(result, project_root)
    }

    /// Apply the two launcher routes that create sibling visible editor windows.
    /// Other launcher routes remain owned by [`acacia_editor::host::EditorHost`].
    pub(super) fn dispatch_host_route(
        &self,
        route: LauncherRoute,
        session: &EditorSession,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let command = match LauncherProjectCommand::parse(route, request) {
            Ok(command) => command,
            Err(response) => return response,
        };
        let result = match &command {
            LauncherProjectCommand::Open { path } => self.open(session, path),
            LauncherProjectCommand::Create { path, template_id } => {
                self.create(session, path, template_id.clone())
            }
        };
        match result {
            Ok(result) => command.success_response(result),
            Err(ProjectWindowError::Project(error)) => command.service_error_response(*error),
            Err(ProjectWindowError::Spawn { source, .. }) => {
                command.failure_response(EditorHostErrorKind::Io, source)
            }
        }
    }

    fn spawn_prepared_project(
        &self,
        result: LauncherProjectResult,
        requested_root: &Path,
    ) -> Result<LauncherProjectResult, ProjectWindowError> {
        let project_root = result
            .project
            .as_ref()
            .map(|project| PathBuf::from(&project.path))
            .unwrap_or_else(|| requested_root.to_path_buf());
        match self.spawn_project_window(&project_root) {
            Ok(()) => Ok(result),
            Err(source) => Err(ProjectWindowError::Spawn { result, source }),
        }
    }

    /// Launch one editor process without forwarding parent process probes or
    /// its live-control socket. Those settings identify this process only and
    /// would otherwise make sibling windows contend for the same endpoint or
    /// unexpectedly enter a test-only startup mode.
    fn spawn_project_window(&self, project_root: &Path) -> std::io::Result<()> {
        self.reap_finished();
        let child = self.command_for_project(project_root).spawn()?;
        self.children.borrow_mut().push(child);
        Ok(())
    }

    pub(super) fn reap_finished(&self) -> usize {
        reap_finished_children(&mut self.children.borrow_mut())
    }

    fn command_for_project(&self, project_root: &Path) -> Command {
        let mut command = Command::new(&self.editor_executable);
        command.env("ACACIA_EDITOR_PROJECT", project_root);
        for key in PROCESS_LOCAL_STARTUP_ENVIRONMENT {
            command.env_remove(key);
        }
        command
    }
}

impl Drop for ProjectWindowCoordinator {
    fn drop(&mut self) {
        reap_finished_children(self.children.get_mut());
    }
}

fn reap_finished_children(children: &mut Vec<Child>) -> usize {
    let mut reaped = 0;
    children.retain_mut(|child| match child.try_wait() {
        Ok(Some(_)) => {
            reaped += 1;
            false
        }
        Ok(None) | Err(_) => true,
    });
    reaped
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::ffi::{OsStr, OsString};
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    use acacia_editor::recent::{LauncherProjectAction, LauncherService, RecentProjectEntry};
    use acacia_editor_protocol::{routes::api, EditorHostValue};

    use super::*;

    fn isolated_session(temp: &tempfile::TempDir) -> EditorSession {
        EditorSession::default().with_launcher(LauncherService::with_recents_path(
            temp.path().join("recent-projects.toml"),
        ))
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
        let release_path = PathBuf::from(
            std::env::var_os("ACACIA_PROJECT_WINDOW_CHILD_RELEASE").expect("child release path"),
        );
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
        let coordinator =
            ProjectWindowCoordinator::new(PathBuf::from("/opt/acacia/bin/acacia-editor-shell"));
        let project = Path::new("/work/games/forest");

        let command = coordinator.command_for_project(project);
        let environment = command_environment(&command);

        assert_eq!(
            command.get_program(),
            OsStr::new("/opt/acacia/bin/acacia-editor-shell")
        );
        assert_eq!(command.get_args().count(), 0);
        assert_eq!(
            environment.get(OsStr::new("ACACIA_EDITOR_PROJECT")),
            Some(&Some(project.as_os_str().to_os_string()))
        );
    }

    #[test]
    fn project_command_does_not_forward_process_local_startup_modes() {
        let coordinator = ProjectWindowCoordinator::new(PathBuf::from("acacia-editor-shell"));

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
    fn open_reports_project_validation_before_attempting_to_spawn() {
        let temp = tempfile::tempdir().expect("tempdir");
        let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
        let session = isolated_session(&temp);

        let error = coordinator
            .open(&session, &temp.path().join("missing-project"))
            .expect_err("invalid project must be rejected");

        assert!(matches!(error, ProjectWindowError::Project(_)));
    }

    #[test]
    fn create_distinguishes_a_post_scaffold_spawn_failure() {
        let temp = tempfile::tempdir().expect("tempdir");
        let project = temp.path().join("created-project");
        let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
        let session = isolated_session(&temp);

        let error = coordinator
            .create(&session, &project, None)
            .expect_err("missing editor executable must reject the spawn");

        let ProjectWindowError::Spawn { result, source } = error else {
            panic!("scaffold success must reach the spawn boundary");
        };
        assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
        let canonical_project = project.canonicalize().expect("scaffolded project path");
        assert_eq!(
            result
                .project
                .as_ref()
                .map(|entry| PathBuf::from(&entry.path)),
            Some(canonical_project)
        );
        assert!(project.join("acacia.toml").is_file());
        assert!(session.project_path().is_empty());
    }

    #[test]
    fn host_open_requires_the_canonical_path_argument() {
        let temp = tempfile::tempdir().expect("tempdir");
        let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
        let session = isolated_session(&temp);
        let request = EditorHostRequest::new(api::LAUNCHER_LAUNCHER_OPEN_PROJECT);

        let response = coordinator.dispatch_host_route(
            LauncherRoute::LauncherLauncherOpenProject,
            &session,
            &request,
        );

        assert_eq!(
            response.error.as_ref().map(|error| &error.kind),
            Some(&EditorHostErrorKind::InvalidArguments)
        );
        assert!(response.value.is_none());
        assert!(session.project_path().is_empty());
    }

    #[test]
    fn host_open_keeps_the_visible_session_on_its_current_project() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().canonicalize().expect("canonical tempdir");
        let current_project = root.join("current-project");
        let candidate_project = root.join("candidate-project");
        let (session, _) =
            EditorSession::create_project(&current_project, None).expect("create current project");
        let session = session.with_launcher(LauncherService::with_recents_path(
            temp.path().join("recent-projects.toml"),
        ));
        EditorSession::create_project(&candidate_project, None).expect("create candidate project");
        let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
        let request = EditorHostRequest::new(api::LAUNCHER_LAUNCHER_OPEN_PROJECT)
            .with_argument("path", candidate_project.display().to_string().into());

        let response = coordinator.dispatch_host_route(
            LauncherRoute::LauncherLauncherOpenProject,
            &session,
            &request,
        );

        assert_eq!(
            response.error.as_ref().map(|error| &error.kind),
            Some(&EditorHostErrorKind::Io)
        );
        assert_eq!(session.project_path(), current_project.to_string_lossy());
    }

    #[test]
    fn host_create_parses_options_and_maps_spawn_failure_to_io() {
        let temp = tempfile::tempdir().expect("tempdir");
        let coordinator = ProjectWindowCoordinator::new(temp.path().join("missing-editor"));
        let session = isolated_session(&temp);
        let project_name = "remote-created";
        let options = EditorHostValue::Object(BTreeMap::from([
            ("name".to_string(), project_name.into()),
            (
                "location".to_string(),
                temp.path().display().to_string().into(),
            ),
            ("templateId".to_string(), "core".into()),
        ]));
        let request = EditorHostRequest::new(api::LAUNCHER_LAUNCHER_CREATE_PROJECT)
            .with_argument("options", options);

        let response = coordinator.dispatch_host_route(
            LauncherRoute::LauncherLauncherCreateProject,
            &session,
            &request,
        );

        assert_eq!(
            response.error.as_ref().map(|error| &error.kind),
            Some(&EditorHostErrorKind::Io)
        );
        assert!(response.value.is_none());
        assert!(temp.path().join(project_name).join("acacia.toml").is_file());
        assert!(session.project_path().is_empty());
    }

    #[test]
    fn host_success_values_keep_the_canonical_launcher_shapes() {
        let project = RecentProjectEntry {
            name: "Forest".to_string(),
            path: "/work/forest".to_string(),
        };
        let result = LauncherProjectResult {
            action: LauncherProjectAction::Created,
            project: Some(project.clone()),
            recent_projects: vec![project],
            message: "Created project.".to_string(),
        };

        let open = LauncherProjectCommand::Open {
            path: PathBuf::from("/work/forest"),
        }
        .success_response(result.clone());
        let Some(EditorHostValue::Object(open_project)) = open.value else {
            panic!("open response must contain LauncherProjectInfo");
        };
        assert_eq!(
            open_project.get("name").and_then(EditorHostValue::as_str),
            Some("Forest")
        );
        assert_eq!(
            open_project.get("status").and_then(EditorHostValue::as_str),
            Some("Valid")
        );

        let create = LauncherProjectCommand::Create {
            path: PathBuf::from("/work/forest"),
            template_id: None,
        }
        .success_response(result);
        let Some(EditorHostValue::Object(create_result)) = create.value else {
            panic!("create response must contain LauncherProjectResult");
        };
        assert_eq!(
            create_result
                .get("action")
                .and_then(EditorHostValue::as_str),
            Some("Created")
        );
        assert!(matches!(
            create_result.get("project"),
            Some(EditorHostValue::Object(_))
        ));
        assert!(matches!(
            create_result.get("recentProjects"),
            Some(EditorHostValue::List(projects)) if projects.len() == 1
        ));
    }
}
