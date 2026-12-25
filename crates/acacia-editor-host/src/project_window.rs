use std::cell::RefCell;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acacia_editor::project::open_project_into_state;
use acacia_editor::project::{RouteWorkerError, resolve_acacia_binary};
use acacia_editor::state::EditorState;
use acacia_editor_protocol::editor_lock::{EditorLockError, ensure_closed};
use acacia_editor_protocol::routes::api;
use acacia_editor_protocol::{EditorHostError, EditorHostErrorKind};
use acacia_project::manifest::normalize_project_dir_input;

use crate::launcher::{failure_reason, run_route, start_editor_command};

pub mod workflow;

/// Owns the process policy for opening a project in a separate editor window.
///
/// The current editor remains a single-project session. Opening or creating a
/// different project therefore has the launcher start another editor, through
/// its route for that, which the `acacia` command line runs, instead of
/// replacing the current session's world, render state, or action closures.
#[derive(Debug)]
pub struct ProjectWindowCoordinator {
    acacia: Result<PathBuf, RouteWorkerError>,
    children: RefCell<Vec<StartingEditor>>,
    /// What went wrong with the starts that ended, for the console.
    failures: RefCell<Vec<String>>,
    pub draft: RefCell<crate::new_project::NewProjectDraft>,
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectWindowError {
    /// An editor has the project open, or its lock could not be read.
    #[error(transparent)]
    EditorLock(#[from] EditorLockError),
    /// The project does not open, or the launcher could not create it.
    #[error("{}", .0.message)]
    Project(EditorHostError),
    #[error("the project was prepared but its editor window could not start: {0}")]
    Spawn(#[source] std::io::Error),
}

impl ProjectWindowCoordinator {
    fn new(acacia: Result<PathBuf, RouteWorkerError>) -> Self {
        Self {
            acacia,
            children: RefCell::new(Vec::new()),
            failures: RefCell::new(Vec::new()),
            draft: RefCell::default(),
        }
    }

    /// Start other windows through the `acacia` command line that ships with
    /// the running editor. One that is not there is reported when a window is
    /// to open, not before.
    pub fn from_installed_cli() -> Self {
        Self::new(resolve_acacia_binary())
    }

    fn acacia(&self) -> std::io::Result<&Path> {
        self.acacia
            .as_deref()
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::NotFound, error.to_string()))
    }

    /// Validate an existing project before launching its editor, and answer the
    /// project's name. The launcher puts the project on its list as it starts
    /// the editor.
    /// The editor opens beside this one, which remains loaded with its current
    /// project. A project that is open already is refused here, where the user
    /// sees why: the editor launched on it would be refused by the project's
    /// lock and exit.
    pub fn open(&self, project_root: &Path) -> Result<String, ProjectWindowError> {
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
        self.spawn_project_window(&project.project_dir)
            .map_err(ProjectWindowError::Spawn)?;
        Ok(project.name)
    }

    /// Have the launcher create the project before launching its editor.
    pub fn create(&self, project_root: &Path, template_id: &str) -> Result<(), ProjectWindowError> {
        let arguments = serde_json::json!({
            "path": project_root.display().to_string(),
            "options": {"templateId": template_id},
        });
        let acacia = self.acacia().map_err(ProjectWindowError::Spawn)?;
        run_route(acacia, api::LAUNCHER_PROJECTS_CREATE, &arguments).map_err(ProjectWindowError::Project)?;
        self.spawn_project_window(project_root)
            .map_err(ProjectWindowError::Spawn)
    }

    /// Have the launcher start one editor process on `project_root`. The
    /// `acacia` that asks it to does not wait for it, and ends once that editor
    /// is ready.
    fn spawn_project_window(&self, project_root: &Path) -> std::io::Result<()> {
        self.reap_finished();
        let mut child = start_editor_command(self.acacia()?, project_root).spawn()?;
        let last_line = child
            .stderr
            .take()
            .map(|stderr| std::thread::spawn(move || last_line_of(stderr)));
        let project = project_root.file_name().unwrap_or(project_root.as_os_str());
        self.children.borrow_mut().push(StartingEditor {
            project: project.to_string_lossy().into_owned(),
            child,
            ended: None,
            last_line,
        });
        Ok(())
    }

    /// Collect the starts that ended, and answer how many did. A start the
    /// launcher refused, or that failed, leaves what it said for
    /// [`Self::take_start_failures`].
    pub fn reap_finished(&self) -> usize {
        reap_finished_children(&mut self.children.borrow_mut(), &mut self.failures.borrow_mut())
    }

    /// Whether a start of another editor has not been seen to its end.
    pub(crate) fn starting(&self) -> bool {
        !self.children.borrow().is_empty()
    }

    /// What the starts that ended unwell said, once, each with the project's name.
    pub fn take_start_failures(&self) -> Vec<String> {
        std::mem::take(&mut self.failures.borrow_mut())
    }
}

/// An `acacia` that starts an editor, and the last line it prints on standard
/// error, read as it goes so that no pipe fills.
#[derive(Debug)]
struct StartingEditor {
    project: String,
    child: Child,
    /// How it ended, and when this saw that.
    ended: Option<(ExitStatus, Instant)>,
    last_line: Option<JoinHandle<Option<String>>>,
}

fn last_line_of(stderr: impl std::io::Read) -> Option<String> {
    let lines = std::io::BufReader::new(stderr).split(b'\n').map_while(Result::ok);
    let printed = lines.map(|line| String::from_utf8_lossy(&line).trim_end().to_owned());
    printed.filter(|line| !line.is_empty()).last()
}

impl Drop for ProjectWindowCoordinator {
    fn drop(&mut self) {
        reap_finished_children(self.children.get_mut(), self.failures.get_mut());
    }
}

/// How long after its end a start waits for the rest of what it printed. A
/// process it left running can hold its pipe open for good.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

fn reap_finished_children(children: &mut Vec<StartingEditor>, failures: &mut Vec<String>) -> usize {
    let mut reaped = 0;
    children.retain_mut(|starting| {
        let status = match starting.ended {
            Some((status, _)) => status,
            None => match starting.child.try_wait() {
                Ok(Some(status)) => {
                    starting.ended = Some((status, Instant::now()));
                    status
                }
                Ok(None) | Err(_) => return true,
            },
        };
        let waited = starting.ended.map_or(Duration::ZERO, |(_, at)| at.elapsed());
        let read = starting.last_line.as_ref().is_none_or(JoinHandle::is_finished);
        if !status.success() && !read && waited < OUTPUT_GRACE {
            return true;
        }
        reaped += 1;
        if !status.success() {
            let said = starting.last_line.take_if(|reader| reader.is_finished());
            let said = said.and_then(|reader| reader.join().ok().flatten()).unwrap_or_default();
            let reason = failure_reason(&said, api::LAUNCHER_EDITOR_START, status);
            failures.push(format!("Could not start an editor on {}: {reason}", starting.project));
        }
        false
    });
    reaped
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/project_window/mod.rs"]
mod tests;
