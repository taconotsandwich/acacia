use std::cell::RefCell;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::task::Waker;
use std::thread::JoinHandle;
use std::time::Duration;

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
#[derive(Debug, Default)]
struct Starts {
    active: usize,
    finished: usize,
    /// What went wrong with the starts that ended, for the console.
    failures: Vec<String>,
    waker: Option<Waker>,
}

#[derive(Debug)]
pub struct ProjectWindowCoordinator {
    acacia: Result<PathBuf, RouteWorkerError>,
    starts: Arc<Mutex<Starts>>,
    waiters: Mutex<Vec<JoinHandle<()>>>,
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
            starts: Arc::default(),
            waiters: Mutex::new(Vec::new()),
            draft: RefCell::default(),
        }
    }

    fn starts(&self) -> MutexGuard<'_, Starts> {
        self.starts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_waker(&self, waker: Waker) {
        let ready = {
            let mut starts = self.starts();
            starts.waker = Some(waker.clone());
            starts.finished > 0 || !starts.failures.is_empty()
        };
        if ready {
            waker.wake();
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
        let _ = self.reap_finished();
        let child = start_editor_command(self.acacia()?, project_root).spawn()?;
        let project = project_root
            .file_name()
            .unwrap_or(project_root.as_os_str())
            .to_string_lossy()
            .into_owned();
        self.watch_child(project, child);
        Ok(())
    }

    fn watch_child(&self, project: String, mut child: Child) {
        let line_rx = child.stderr.take().map(|stderr| {
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::spawn(move || {
                let _ = tx.send(last_line_of(stderr));
            });
            rx
        });
        self.starts().active += 1;
        let starts = Arc::clone(&self.starts);
        let waiter = std::thread::spawn(move || {
            let status = child.wait();
            let failure = match status {
                Ok(status) if status.success() => None,
                Ok(status) => {
                    let said = line_rx
                        .and_then(|rx| rx.recv_timeout(OUTPUT_GRACE).ok())
                        .flatten()
                        .unwrap_or_default();
                    let reason = failure_reason(&said, api::LAUNCHER_EDITOR_START, status);
                    Some(format!("Could not start an editor on {project}: {reason}"))
                }
                Err(error) => Some(format!("Could not start an editor on {project}: {error}")),
            };
            let wake = {
                let mut starts = starts.lock().unwrap_or_else(PoisonError::into_inner);
                starts.active = starts.active.saturating_sub(1);
                starts.finished += 1;
                if let Some(failure) = failure {
                    starts.failures.push(failure);
                }
                starts.waker.clone()
            };
            if let Some(waker) = wake {
                waker.wake();
            }
        });
        self.waiters.lock().unwrap_or_else(PoisonError::into_inner).push(waiter);
    }

    /// Collect the starts that ended, and answer how many did. A start the
    /// launcher refused, or that failed, leaves what it said for
    /// [`Self::take_start_failures`].
    pub fn reap_finished(&self) -> usize {
        let mut waiters = self.waiters.lock().unwrap_or_else(PoisonError::into_inner);
        let mut still_running = Vec::with_capacity(waiters.len());
        for waiter in waiters.drain(..) {
            if waiter.is_finished() {
                let _ = waiter.join();
            } else {
                still_running.push(waiter);
            }
        }
        *waiters = still_running;
        drop(waiters);
        std::mem::take(&mut self.starts().finished)
    }

    #[cfg(all(test, feature = "import-worker-fixtures"))]
    fn active_count(&self) -> usize {
        self.starts().active
    }

    #[cfg(all(test, feature = "import-worker-fixtures"))]
    fn wait_for_children(&self) {
        let waiters: Vec<_> = self
            .waiters
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect();
        for waiter in waiters {
            let _ = waiter.join();
        }
    }

    /// What the starts that ended unwell said, once, each with the project's name.
    pub fn take_start_failures(&self) -> Vec<String> {
        std::mem::take(&mut self.starts().failures)
    }
}

fn last_line_of(stderr: impl std::io::Read) -> Option<String> {
    let lines = std::io::BufReader::new(stderr).split(b'\n').map_while(Result::ok);
    let printed = lines.map(|line| String::from_utf8_lossy(&line).trim_end().to_owned());
    printed.filter(|line| !line.is_empty()).last()
}

impl Drop for ProjectWindowCoordinator {
    fn drop(&mut self) {
        let _ = self.reap_finished();
    }
}

/// How long after its end a start waits for the rest of what it printed. A
/// process it left running can hold its pipe open for good.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/project_window/mod.rs"]
mod tests;
