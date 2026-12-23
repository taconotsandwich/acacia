//! The Project routes the editor leaves to the `acacia` command line, each in a
//! child process of its own. The editor links no build, run or test pipeline,
//! and `acacia-cli` links the editor, so the pipelines are reached as a process.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acacia_editor_protocol::jobs::{JobId, JobStore};
use acacia_paths::install::{InstallLayout, Tool};
use acacia_process_supervisor::{ProcessContainment, child_has_exited};
use serde_json::Value;

use super::process::BuildCancelHandle;

/// How long a cancelled worker gets to stop its own children, which run in
/// process groups this process cannot reach, before it is killed. The command
/// line gives a child of its own five seconds.
const CANCEL_GRACE: Duration = Duration::from_secs(10);

/// How long to wait for the end of the output of a worker that has exited. A
/// process it left running, such as the adb daemon, can hold its pipes open.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

const POLL: Duration = Duration::from_millis(15);

/// A Project route ready to run in a worker.
#[derive(Clone, Debug)]
pub struct RouteWorker {
    pub project_dir: PathBuf,
    /// The `acacia` executable to run.
    pub acacia_bin: PathBuf,
    pub api: &'static str,
    pub arguments: Value,
}

/// Why a route run in a worker did not succeed.
#[derive(Clone, Debug, PartialEq)]
pub enum RouteWorkerError {
    NoOpenProject,
    /// The `acacia` executable could not be located.
    CliNotFound(String),
    /// The worker could not be started or watched.
    Spawn(String),
    Cancelled,
    RouteFailed {
        message: String,
        /// What the route made before it failed, as the report of a check that
        /// found errors.
        value: Option<Value>,
    },
}

impl std::fmt::Display for RouteWorkerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoOpenProject => write!(f, "No project is open."),
            Self::CliNotFound(detail) => write!(f, "{detail}"),
            Self::Spawn(detail) => write!(f, "Could not launch the acacia CLI: {detail}"),
            Self::Cancelled => write!(f, "Cancelled."),
            Self::RouteFailed { message, .. } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for RouteWorkerError {}

/// Check that a project is open and find the `acacia` executable, so a missing
/// one is reported before any worker starts.
pub fn prepare_route_worker(
    project_path: &str,
    api: &'static str,
    arguments: Value,
) -> Result<RouteWorker, RouteWorkerError> {
    if project_path.is_empty() {
        return Err(RouteWorkerError::NoOpenProject);
    }
    Ok(RouteWorker {
        project_dir: PathBuf::from(project_path),
        acacia_bin: resolve_acacia_binary()?,
        api,
        arguments,
    })
}

/// Locate the `acacia` CLI that ships with the running editor. A bundled
/// editor uses only its own bundle's CLI; an editor run from cargo output
/// takes the CLI beside it, then an `acacia` on `PATH`.
pub fn resolve_acacia_binary() -> Result<PathBuf, RouteWorkerError> {
    resolve_acacia_binary_in(InstallLayout::current().as_ref(), || {
        acacia_fs::find_executable(&Tool::Cli.file_name())
    })
}

fn resolve_acacia_binary_in(
    layout: Option<&InstallLayout>,
    on_path: impl FnOnce() -> Option<PathBuf>,
) -> Result<PathBuf, RouteWorkerError> {
    let installed = layout.map(|layout| layout.tool(Tool::Cli));
    if let Some(cli) = installed.as_ref().filter(|cli| cli.is_file()) {
        return Ok(cli.clone());
    }
    if let (Some(InstallLayout::Bundle(_)), Some(cli)) = (layout, &installed) {
        return Err(RouteWorkerError::CliNotFound(format!(
            "this install has no `acacia` CLI at {}; rebuild the bundle",
            cli.display()
        )));
    }
    if let Some(cli) = on_path() {
        return Ok(cli);
    }
    let looked = installed
        .map(|cli| format!("at {} and on PATH", cli.display()))
        .unwrap_or_else(|| "on PATH".to_string());
    Err(RouteWorkerError::CliNotFound(format!(
        "could not find the `acacia` CLI (looked {looked}); build it with \
         `cargo build -p acacia-cli` or install it with \
         `cargo install --path crates/acacia-cli`"
    )))
}

impl RouteWorker {
    /// Run the route as the work of `job`, a job of the session that holds the
    /// project, and answer the value it made. Each line the worker prints goes to
    /// `on_line` as it arrives. Once `cancel` is tripped the worker stops, with
    /// all it started. Blocks until the worker is gone.
    pub fn run(
        &self,
        job: &JobId,
        cancel: &BuildCancelHandle,
        on_line: impl FnMut(String),
    ) -> Result<Value, RouteWorkerError> {
        self.run_with_grace(job, cancel, CANCEL_GRACE, on_line)
    }

    fn run_with_grace(
        &self,
        job: &JobId,
        cancel: &BuildCancelHandle,
        grace: Duration,
        mut on_line: impl FnMut(String),
    ) -> Result<Value, RouteWorkerError> {
        if cancel.is_cancelled() {
            return Err(RouteWorkerError::Cancelled);
        }
        let mut command = Command::new(&self.acacia_bin);
        command
            .args(["--worker-job", job.as_str(), "internal", "route", self.api, "--project"])
            .arg(&self.project_dir)
            .current_dir(&self.project_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        acacia_process_supervisor::propagate_trace_env(&mut command);
        let (child, containment) =
            ProcessContainment::spawn(&mut command).map_err(|error| RouteWorkerError::Spawn(error.to_string()))?;

        let mut error_line = None;
        let status = self
            .watch(child, &containment, cancel, grace, &mut |line| {
                if let Some(error) = line.strip_prefix("error: ") {
                    error_line = Some(error.to_owned());
                }
                on_line(line);
            })
            .map_err(|error| {
                let _ = containment.terminate();
                RouteWorkerError::Spawn(error.to_string())
            })?;
        match status {
            Some(status) => self.outcome(job, status, error_line),
            None => Err(RouteWorkerError::Cancelled),
        }
    }

    /// Hand the worker its arguments and wait for its end. The answer is `None`
    /// for a worker that was cancelled, with nothing of its group left.
    fn watch(
        &self,
        mut child: Child,
        containment: &ProcessContainment,
        cancel: &BuildCancelHandle,
        grace: Duration,
        on_line: &mut dyn FnMut(String),
    ) -> std::io::Result<Option<ExitStatus>> {
        // The worker stops when this pipe closes, also when this process dies.
        let mut lifetime = child.stdin.take();
        if let Some(input) = &mut lifetime {
            // A worker that is gone already says why in its output.
            let _ = writeln!(input, "{}", self.arguments);
        }
        let (line_tx, lines) = channel();
        let readers = [
            read_lines(child.stdout.take(), line_tx.clone()),
            read_lines(child.stderr.take(), line_tx),
        ];
        let mut cancelled_at = None;
        while !child_has_exited(&mut child)? {
            deliver(&lines, on_line);
            if cancel.is_cancelled() {
                drop(lifetime.take());
                if cancelled_at.get_or_insert_with(Instant::now).elapsed() >= grace {
                    containment.terminate()?;
                }
            }
            std::thread::sleep(POLL);
        }
        // The worker is reaped last, as its process group is its own until then.
        let exited = Instant::now();
        loop {
            let is_last = readers.iter().all(JoinHandle::is_finished) || exited.elapsed() >= OUTPUT_GRACE;
            deliver(&lines, on_line);
            let cancelled = cancel.is_cancelled();
            if cancelled {
                containment.terminate()?;
            }
            if is_last {
                let status = child.wait()?;
                return Ok((!cancelled).then_some(status));
            }
            std::thread::sleep(POLL);
        }
    }

    /// What the worker left in the record of `job`, or how it ended when it left
    /// nothing there.
    fn outcome(&self, job: &JobId, status: ExitStatus, error_line: Option<String>) -> Result<Value, RouteWorkerError> {
        let mut result = JobStore::result(&self.project_dir, job.as_str()).unwrap_or_default();
        let value = result.get_mut("value").map(Value::take);
        match (result.get("error"), value) {
            (Some(error), _) if error["code"] == "cancelled" => Err(RouteWorkerError::Cancelled),
            (Some(error), value) => Err(RouteWorkerError::RouteFailed {
                message: error["message"].as_str().unwrap_or_default().to_owned(),
                value,
            }),
            (None, Some(value)) => Ok(value),
            (None, None) => Err(RouteWorkerError::RouteFailed {
                message: error_line.unwrap_or_else(|| format!("The acacia CLI left no result ({status}).")),
                value: None,
            }),
        }
    }
}

fn deliver(lines: &Receiver<String>, on_line: &mut dyn FnMut(String)) {
    lines.try_iter().for_each(on_line);
}

/// Send each line of a child's pipe to `tx` until the pipe ends or nothing
/// takes them any longer.
fn read_lines(pipe: Option<impl std::io::Read + Send + 'static>, tx: Sender<String>) -> JoinHandle<()> {
    use std::io::BufRead;
    std::thread::spawn(move || {
        let lines = pipe.into_iter().flat_map(|pipe| std::io::BufReader::new(pipe).lines());
        for line in lines.map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
#[path = "../../tests/project/build/worker/mod.rs"]
mod tests;
