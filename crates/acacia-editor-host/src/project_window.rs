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

pub mod workflow;

/// Owns the process policy for opening a project in a separate editor window.
///
/// The current editor remains a single-project session. Opening or creating a
/// different project therefore launches a clean child process instead of
/// replacing the current session's world, render state, or action closures.
#[derive(Debug)]
pub struct ProjectWindowCoordinator {
    editor_executable: PathBuf,
    children: RefCell<Vec<Child>>,
    pub draft: RefCell<crate::new_project::NewProjectDraft>,
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectWindowError {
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
            draft: RefCell::default(),
        }
    }

    /// Bind child-window launches to the exact editor executable that owns the
    /// composition root. A macOS app-bundle run resolves to the binary inside
    /// the bundle, which is also the correct target for a sibling window.
    pub fn from_current_process() -> std::io::Result<Self> {
        Ok(Self::new(std::env::current_exe()?))
    }

    /// Validate and record an existing project before launching its editor.
    /// The supplied session remains loaded with its current project.
    pub fn open(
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
    pub fn create(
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
    pub fn dispatch_host_route(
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

    pub fn reap_finished(&self) -> usize {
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

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/project_window/mod.rs"]
mod tests;
