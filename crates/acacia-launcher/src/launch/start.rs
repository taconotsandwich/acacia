//! Starting an editor on a project, windowed or headless, and following it
//! until it is ready.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use acacia_editor_protocol::editor_lock::{EditorRecord, HostMode, OpenEditor};
use acacia_editor_protocol::startup::snapshot::StepDuration;
use acacia_editor_protocol::startup::{StartupStep, unix_now_ms};
use acacia_paths::install::Tool;

use super::headless::{HeadlessLaunch, HeadlessOptions, spawn_host};
use super::progress::{OpeningOutcome, OpeningProgress, progress_fraction, read_history};
use super::watch::{EditorProcess, Followed, follow_start};
use super::{EditorLaunch, Launch, launch_plan_with_editor, resolve_tool, start_editor};
use crate::LauncherError;
use crate::config::LauncherConfig;
use crate::presentation::opening::step_title;
use crate::sessions::editor_record;
use crate::store::LauncherStore;

/// An editor that was spawned on a project it does not have open yet. Dropping
/// it leaves the editor running.
pub struct StartingEditor {
    project: PathBuf,
    launch: StartingLaunch,
}

enum StartingLaunch {
    Windowed {
        launch: EditorLaunch,
        /// How long each step took the last time the project opened.
        history: Vec<StepDuration>,
    },
    Headless(HeadlessLaunch),
}

/// An editor that has its project open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartedEditor {
    pub project: PathBuf,
    /// Its process, and where it answers. A windowed editor whose control
    /// endpoint did not open answers nowhere.
    pub record: EditorRecord,
}

impl fmt::Display for StartedEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let editor = OpenEditor {
            record: Some(self.record.clone()),
        };
        write!(f, "{} is open in {editor}", self.project.display())
    }
}

impl StartingEditor {
    /// Start the windowed editor that ships with `program` on `project`, and
    /// put the project on the launcher's list as the one opened last.
    pub(crate) fn windowed(
        store: &LauncherStore,
        config: &mut LauncherConfig,
        program: &Path,
        project: PathBuf,
    ) -> Result<Self, LauncherError> {
        let history = read_history(&store.startup_files(&project));
        let plan = launch_plan_with_editor(store, project.clone(), resolve_tool(program, Tool::Editor)?)?;
        match start_editor(store, config, plan)? {
            Launch::Started(launch) => Ok(Self {
                project,
                launch: StartingLaunch::Windowed { launch, history },
            }),
            Launch::AlreadyOpen(editor) => Err(LauncherError::ProjectInUse {
                path: project.display().to_string(),
                editor,
            }),
        }
    }

    /// Start the headless editor that ships with `program` on `project`. The
    /// project's editor lock refuses it when another editor holds that.
    pub fn headless(program: &Path, project: PathBuf, options: &HeadlessOptions) -> Result<Self, LauncherError> {
        let launch = spawn_host(&resolve_tool(program, Tool::Cli)?, &project, options)?;
        Ok(Self {
            project,
            launch: StartingLaunch::Headless(launch),
        })
    }

    /// Wait until the editor is ready, telling `report` how far it is, from 0
    /// to 1, and the step it is on. Setting `stop` stops the editor. One whose
    /// project does not open stays up when it can show why.
    pub fn follow(self, stop: &AtomicBool, report: &dyn Fn(f32, &str)) -> Result<StartedEditor, LauncherError> {
        let project = self.project;
        let (editor, record) = match self.launch {
            StartingLaunch::Windowed { launch, history } => follow_windowed(&project, launch, &history, stop, report),
            StartingLaunch::Headless(mut launch) => {
                report(0.0, step_title(StartupStep::Project));
                let record = launch.follow(&project, stop);
                (EditorProcess::Spawned(launch.child), record)
            }
        };
        reap(editor);
        Ok(StartedEditor {
            project,
            record: record?,
        })
    }
}

fn follow_windowed(
    project: &Path,
    launch: EditorLaunch,
    history: &[StepDuration],
    stop: &AtomicBool,
    report: &dyn Fn(f32, &str),
) -> (EditorProcess, Result<EditorRecord, LauncherError>) {
    let pid = launch.child.id();
    let progress = Mutex::new(OpeningProgress::new(true, unix_now_ms()));
    let wake = || {
        let progress = progress.lock().unwrap().clone();
        if let Some(step) = progress.running() {
            let fraction = progress_fraction(&progress, history, unix_now_ms());
            report(fraction, step_title(step.step));
        }
    };
    let followed = Followed {
        project,
        files: &launch.files,
        log: &launch.log_path,
        log_start: launch.log_start,
        stop,
        progress: &progress,
        wake: &wake,
    };
    let mut editor = EditorProcess::Spawned(launch.child);
    let record = match follow_start(&followed, &mut editor) {
        OpeningOutcome::Ready => editor_record(project, pid).map(|record| {
            record.unwrap_or(EditorRecord {
                pid,
                mode: HostMode::Live,
                endpoint: None,
            })
        }),
        OpeningOutcome::Failed { reason } => Err(LauncherError::ProjectNotOpened(reason)),
        OpeningOutcome::Cancelled => Err(LauncherError::StartCancelled),
        OpeningOutcome::Exited { status, log_tail, .. } => Err(LauncherError::EditorExited {
            status: status.unwrap_or_else(|| "an unknown status".into()),
            output: log_tail.join("\n"),
            log: launch.log_path.display().to_string(),
        }),
        OpeningOutcome::NotStarted { reason } | OpeningOutcome::Unfollowable { reason } => {
            Err(LauncherError::StartNotFollowed(reason))
        }
    };
    (editor, record)
}

/// Collect the exit of an editor that outlives its start, from a thread of its
/// own: an exited child nobody waits for still counts as a running process, and
/// its project as open.
fn reap(editor: EditorProcess) {
    if let EditorProcess::Spawned(mut child) = editor {
        std::thread::spawn(move || child.wait());
    }
}

#[cfg(all(test, unix))]
#[path = "../tests/launch/start.rs"]
mod tests;
