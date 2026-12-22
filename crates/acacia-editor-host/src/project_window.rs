use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use acacia_editor::host::object;
use acacia_editor::host::route_args::string_arg;
use acacia_editor::project::open_project_into_state;
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorState;
use acacia_editor_protocol::editor_lock::{EditorLockError, ensure_closed};
use acacia_editor_protocol::routes::{LauncherRoute, api};
use acacia_editor_protocol::{
    EditorHostError, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use acacia_project::manifest::normalize_project_dir_input;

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
    /// An editor has the project open, or its lock could not be read.
    #[error(transparent)]
    EditorLock(#[from] EditorLockError),
    /// The project does not open, or the launcher could not create or list it.
    #[error("{}", .0.message)]
    Project(EditorHostError),
    #[error("the project was prepared but its editor window could not start: {0}")]
    Spawn(#[source] std::io::Error),
}

/// A project an editor window was started on.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenedProject {
    pub name: String,
    /// The project as the launcher's list shows it, when the session has a
    /// launcher.
    pub listed: Option<EditorHostValue>,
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
    /// The supplied session remains loaded with its current project. A project
    /// that is open already is refused here, where the user sees why: the
    /// editor launched on it would be refused by the project's lock and exit.
    pub fn open(&self, session: &mut EditorSession, project_root: &Path) -> Result<OpenedProject, ProjectWindowError> {
        if let Ok(project_dir) = normalize_project_dir_input(project_root) {
            ensure_closed(&project_dir)?;
        }
        let (project, _) =
            open_project_into_state(&mut EditorState::default(), project_root, None).map_err(|error| {
                ProjectWindowError::Project(EditorHostError {
                    kind: EditorHostErrorKind::Project,
                    message: error.to_string(),
                })
            })?;
        let listed = session
            .record_opened_project(&project.project_dir)
            .map_err(ProjectWindowError::Project)?;
        self.spawn_project_window(&project.project_dir)
            .map_err(ProjectWindowError::Spawn)?;
        Ok(OpenedProject {
            name: project.name,
            listed,
        })
    }

    /// Have the launcher create the project before launching its editor. The
    /// supplied session remains loaded with its current project.
    pub fn create(
        &self,
        session: &mut EditorSession,
        project_root: &Path,
        template_id: &str,
    ) -> Result<(), ProjectWindowError> {
        let request = EditorHostRequest::new(api::LAUNCHER_PROJECTS_CREATE)
            .with_argument("path", project_root.display().to_string().into())
            .with_argument("options", object([("templateId", template_id.into())]));
        let created = session.dispatch_launcher_route(LauncherRoute::LauncherLauncherCreateProject, &request);
        if let Some(error) = created.error {
            return Err(ProjectWindowError::Project(error));
        }
        self.spawn_project_window(project_root)
            .map_err(ProjectWindowError::Spawn)
    }

    /// Answer `Editor.Start` by opening the project in a sibling window.
    pub fn open_route(&self, session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let (kind, message) = match self.open(session, Path::new(&path)) {
            Ok(project) => return EditorHostResponse::success(project.listed),
            Err(ProjectWindowError::EditorLock(error)) => (EditorHostErrorKind::State, error.to_string()),
            Err(ProjectWindowError::Project(error)) => (error.kind, error.message),
            Err(ProjectWindowError::Spawn(error)) => (EditorHostErrorKind::IO, error.to_string()),
        };
        EditorHostResponse::error(kind, format!("Open project failed: {message}"))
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
        acacia_project::toolchain::editor_process_command(&self.editor_executable, project_root)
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
