//! The launcher as an editor reaches it: through the `acacia` command line,
//! which runs the Launcher routes. The editor links no launcher code, and
//! `acacia-cli` links the editor, so each call is a process.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use acacia_editor::launcher::{RecentProjectEntry, SessionLauncher};
use acacia_editor::project::resolve_acacia_binary;
use acacia_editor_protocol::editor_lock::{EditorRecord, find_editor};
use acacia_editor_protocol::routes::api;
use acacia_editor_protocol::{EditorHostError, EditorHostErrorKind};
use acacia_paths::AcaciaPaths;
use serde_json::{Value, json};

/// How many of the projects the launcher lists, the one opened last first, the
/// menu of recent projects shows. The launcher keeps this many as recent.
const RECENT_PROJECTS_SHOWN: usize = 20;

/// The command that runs `api` with `arguments` for the `acacia` at `acacia`.
fn route_command(acacia: &Path, api: &str, arguments: &Value) -> Command {
    let mut command = Command::new(acacia);
    command.args(["run", api, "--args"]).arg(arguments.to_string());
    command
}

/// The command that starts a windowed editor on `project` through the launcher.
/// It ends when that editor is ready, and the editor outlives it.
pub(crate) fn start_editor_command(acacia: &Path, project: &Path) -> Command {
    let mut command = route_command(
        acacia,
        api::LAUNCHER_EDITOR_START,
        &json!({"project": project.display().to_string()}),
    );
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    command
}

/// Why `acacia run api` failed: the last line it printed on standard error, as
/// the command line words an error, or else how it ended.
pub(crate) fn failure_reason(stderr: &str, api: &str, status: ExitStatus) -> String {
    let last = stderr.lines().rev().find(|line| !line.trim().is_empty());
    last.map_or_else(
        || format!("`acacia run {api}` ended with {status}."),
        |line| line.strip_prefix("error: ").unwrap_or(line).to_owned(),
    )
}

/// Run the Launcher route `api` in an `acacia` process, and answer the value it
/// prints. The process ends before this returns.
pub(crate) fn run_route(acacia: &Path, api: &str, arguments: &Value) -> Result<Value, EditorHostError> {
    let output = route_command(acacia, api, arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| EditorHostError {
            kind: EditorHostErrorKind::ExternalTool,
            message: format!("Could not run {}: {error}", acacia.display()),
        })?;
    let failed = |message: String| EditorHostError {
        kind: EditorHostErrorKind::Project,
        message,
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(failed(failure_reason(&stderr, api, output.status)));
    }
    let printed = String::from_utf8_lossy(&output.stdout);
    match printed.trim() {
        "" => Ok(Value::Null),
        printed => serde_json::from_str(printed)
            .map_err(|error| failed(format!("`acacia run {api}` printed no JSON: {error}"))),
    }
}

/// Start a headless editor on `project` through the launcher with the `acacia`
/// that ships with this program, and wait until it is ready. It touches no
/// launcher's files, and blocks its thread.
pub fn host_headless(project: PathBuf, idle_timeout: Option<Duration>) -> Result<EditorRecord, EditorHostError> {
    let acacia = resolve_acacia_binary().map_err(|error| EditorHostError {
        kind: EditorHostErrorKind::ExternalTool,
        message: error.to_string(),
    })?;
    let mut arguments = json!({"project": project.display().to_string(), "headless": true});
    if let Some(timeout) = idle_timeout {
        arguments["idleTimeoutSeconds"] = timeout.as_secs().into();
    }
    run_route(&acacia, api::LAUNCHER_EDITOR_START, &arguments)?;
    let open = find_editor(&project).map_err(|error| EditorHostError {
        kind: EditorHostErrorKind::IO,
        message: error.to_string(),
    })?;
    open.and_then(|editor| editor.record).ok_or_else(|| EditorHostError {
        kind: EditorHostErrorKind::State,
        message: format!("No editor has {} open though one was started on it.", project.display()),
    })
}

/// What the threads of a [`CliLauncher`] have to tell, and whether one reads.
#[derive(Debug, Default)]
struct Work {
    /// A thread is reading the list.
    reading: bool,
    /// The list was asked for again while a thread read it.
    read_again: bool,
    /// The list as the last read that ended found it.
    read: Option<Vec<RecentProjectEntry>>,
    failures: Vec<EditorHostError>,
}

/// The launcher's project list, read and changed by the Launcher routes of the
/// `acacia` command line. Every call is a process, so each runs on a thread of
/// its own and the session takes the answer later.
#[derive(Clone, Debug)]
pub struct CliLauncher {
    acacia: PathBuf,
    state_file: PathBuf,
    work: Arc<Mutex<Work>>,
}

impl CliLauncher {
    /// The launcher whose files are under `paths`, reached through `acacia`.
    pub fn new(acacia: PathBuf, paths: &AcaciaPaths) -> Self {
        Self {
            acacia,
            state_file: paths.launcher_state_file(),
            work: Arc::default(),
        }
    }

    /// The launcher of the user whose folders are `paths`, reached through the
    /// `acacia` that ships with this program. Without one the session shows no
    /// project list.
    pub fn of_user(paths: &AcaciaPaths) -> Option<Self> {
        match resolve_acacia_binary() {
            Ok(acacia) => Some(Self::new(acacia, paths)),
            Err(error) => {
                tracing::warn!(%error, "the editor shows no recent projects without the acacia command line");
                None
            }
        }
    }

    fn work(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The projects the launcher lists that were opened, the one opened last
    /// first.
    fn read_recent_projects(&self) -> Vec<RecentProjectEntry> {
        let listed = run_route(&self.acacia, api::LAUNCHER_PROJECTS_LIST, &json!({}));
        let Ok(Value::Array(projects)) = listed else {
            return Vec::new();
        };
        projects
            .iter()
            .filter(|project| !project["lastOpened"].is_null())
            .filter_map(|project| {
                let path = PathBuf::from(project["path"].as_str()?);
                Some(RecentProjectEntry {
                    name: project["name"].as_str()?.to_owned(),
                    path: path.canonicalize().unwrap_or(path).display().to_string(),
                })
            })
            .take(RECENT_PROJECTS_SHOWN)
            .collect()
    }
}

impl SessionLauncher for CliLauncher {
    fn recents_file(&self) -> PathBuf {
        self.state_file.clone()
    }

    fn request_recent_projects(&self) {
        {
            let mut work = self.work();
            if work.reading {
                work.read_again = true;
                return;
            }
            work.reading = true;
        }
        let launcher = self.clone();
        std::thread::spawn(move || {
            loop {
                let recents = launcher.read_recent_projects();
                let mut work = launcher.work();
                work.read = Some(recents);
                if !std::mem::take(&mut work.read_again) {
                    work.reading = false;
                    return;
                }
            }
        });
    }

    fn take_recent_projects(&self) -> Option<Vec<RecentProjectEntry>> {
        self.work().read.take()
    }

    fn forget_recent_projects(&self, missing_only: bool) {
        let launcher = self.clone();
        std::thread::spawn(move || {
            let arguments = json!({"missingOnly": missing_only});
            if let Err(error) = run_route(&launcher.acacia, api::LAUNCHER_PROJECTS_CLEAR_RECENT, &arguments) {
                launcher.work().failures.push(error);
            }
        });
    }

    fn take_forget_error(&self) -> Option<EditorHostError> {
        let mut work = self.work();
        (!work.failures.is_empty()).then(|| work.failures.remove(0))
    }
}

#[cfg(test)]
#[path = "tests/launcher.rs"]
pub(crate) mod tests;
