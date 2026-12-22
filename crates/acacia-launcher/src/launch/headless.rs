//! A headless editor: the CLI hosting a project's session in a process of its
//! own.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use acacia_editor_protocol::editor_lock::{EditorRecord, editor_dir};

use super::watch::{LOG_TAIL_LINES, describe, log_tail};
use crate::LauncherError;
use crate::sessions::editor_record;

/// The time between two looks at a host that is starting.
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// How a headless editor runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeadlessOptions {
    /// Where it answers; `None` lets it choose.
    pub socket: Option<PathBuf>,
    /// How long it stays with no client and no work; `None` keeps it until it
    /// is closed.
    pub idle_timeout: Option<Duration>,
}

/// A headless editor that was spawned, and the log its stderr goes to.
pub(crate) struct HeadlessLaunch {
    pub(crate) child: Child,
    log: PathBuf,
}

/// Start `host`, the CLI, as the headless editor of `project`.
pub(crate) fn spawn_host(
    host: &Path,
    project: &Path,
    options: &HeadlessOptions,
) -> Result<HeadlessLaunch, LauncherError> {
    if let Some(socket) = &options.socket
        && socket.try_exists()?
    {
        return Err(LauncherError::SocketExists(socket.display().to_string()));
    }
    let directory = editor_dir(project);
    let log_error = |source| LauncherError::LaunchLog {
        path: directory.display().to_string(),
        source,
    };
    let staging_log = staging_log_path(&directory);
    let stderr = fs::create_dir_all(&directory)
        .and_then(|()| File::create(&staging_log))
        .map_err(log_error)?;
    let child = host_command(host, project, options)
        .stderr(stderr)
        .spawn()
        .map_err(|source| {
            let _ = fs::remove_file(&staging_log);
            LauncherError::EditorSpawn {
                path: host.display().to_string(),
                source,
            }
        })?;
    let log = rename_host_log(staging_log, &directory, child.id());
    Ok(HeadlessLaunch { child, log })
}

fn host_command(host: &Path, project: &Path, options: &HeadlessOptions) -> Command {
    let mut command = acacia_project::toolchain::editor_process_command(host, project);
    command
        .args(["internal", "editor-host", "--project"])
        .arg(project)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    if let Some(socket) = &options.socket {
        command.arg("--socket").arg(socket);
    }
    if let Some(idle_timeout) = options.idle_timeout {
        command.arg("--idle-timeout").arg(idle_timeout.as_secs().to_string());
    }
    // A group of its own, so Ctrl-C at the terminal of the program that starts
    // it stops only that program.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    acacia_process_supervisor::propagate_trace_env(&mut command);
    command
}

impl HeadlessLaunch {
    /// Wait until the editor record of `project` says where this host answers,
    /// so that any program can find it. Setting `stop` stops the host.
    ///
    /// No deadline: a first start downloads the pinned .NET SDK for as long as
    /// the network takes, and the host bounds that itself. A host that fails
    /// exits.
    pub(crate) fn follow(&mut self, project: &Path, stop: &AtomicBool) -> Result<EditorRecord, LauncherError> {
        loop {
            if stop.load(Ordering::Relaxed) {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return Err(LauncherError::StartCancelled);
            }
            let status = self.child.try_wait().map_err(|error| {
                LauncherError::StartNotFollowed(format!("could not watch the editor process: {error}"))
            })?;
            if let Some(status) = status {
                return Err(LauncherError::EditorExited {
                    status: describe(status),
                    output: log_tail(&self.log, 0, LOG_TAIL_LINES).join("\n"),
                    log: self.log.display().to_string(),
                });
            }
            if let Some(record) = editor_record(project, self.child.id())?
                && record.endpoint.is_some()
            {
                return Ok(record);
            }
            std::thread::sleep(LOOK_INTERVAL);
        }
    }
}

/// Where a host's stderr goes until its process id is known.
fn staging_log_path(directory: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    directory.join(format!("host-starting-{}-{nanos:x}-{sequence}.log", std::process::id()))
}

/// Name the log after the host, which keeps writing to it. A log that cannot be
/// renamed stays where it is.
fn rename_host_log(staging_log: PathBuf, directory: &Path, host_pid: u32) -> PathBuf {
    let target = directory.join(format!("host-{host_pid}.log"));
    match fs::rename(&staging_log, &target) {
        Ok(()) => target,
        Err(_) => staging_log,
    }
}

#[cfg(test)]
#[path = "../tests/launch/headless.rs"]
mod tests;
