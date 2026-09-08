use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use acacia_core::AssetId;

const POLL_INTERVAL: Duration = Duration::from_millis(10);
#[cfg(windows)]
const TASKKILL_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub(super) enum Error {
    Run(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Run(message) => formatter.write_str(message),
        }
    }
}

#[cfg(windows)]
type ProcessTree = acacia_process_supervisor::ProcessContainment;

#[cfg(not(windows))]
struct ProcessTree;

struct CaptureDirectory(PathBuf);

impl CaptureDirectory {
    fn create() -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "acacia-video-child-output-{}-{}",
            std::process::id(),
            AssetId::new()
        ));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn read(&self) -> std::io::Result<(Vec<u8>, Vec<u8>)> {
        Ok((
            std::fs::read(self.path().join("stdout"))?,
            std::fs::read(self.path().join("stderr"))?,
        ))
    }
}

impl Drop for CaptureDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn output(
    command: &mut Command,
    label: &str,
    timeout: Duration,
) -> Result<Output, Error> {
    let capture = CaptureDirectory::create()
        .map_err(|error| Error::Run(format!("{label}: create output capture: {error}")))?;
    let stdout = File::create(capture.path().join("stdout"))
        .map_err(|error| Error::Run(format!("{label}: create stdout capture: {error}")))?;
    let stderr = File::create(capture.path().join("stderr"))
        .map_err(|error| Error::Run(format!("{label}: create stderr capture: {error}")))?;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));
    let (mut child, process_tree) = spawn_process_tree(command)?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                println!(
                    "watchdog label={label} elapsed_ms={} timeout_ms={}",
                    started.elapsed().as_millis(),
                    timeout.as_millis()
                );
                return finished_output(&capture, label, status);
            }
            Ok(None) if started.elapsed() >= timeout => {
                let termination = terminate_process_tree(&mut child, &process_tree);
                let captured = capture.read();
                return Err(Error::Run(child_failure(
                    label,
                    &format!(
                        "exceeded the stated {} second timeout; {termination}",
                        timeout.as_secs(),
                    ),
                    captured,
                )));
            }
            Ok(None) => std::thread::sleep(POLL_INTERVAL),
            Err(error) => {
                let termination = terminate_process_tree(&mut child, &process_tree);
                let captured = capture.read();
                return Err(Error::Run(child_failure(
                    label,
                    &format!("could not poll child: {error}; {termination}"),
                    captured,
                )));
            }
        }
    }
}

#[cfg(windows)]
fn spawn_process_tree(command: &mut Command) -> Result<(Child, ProcessTree), Error> {
    // The supervisor suspends the root until a kill-on-close Job Object owns it,
    // closing the parent-exit race before Cargo or rustc can spawn descendants.
    ProcessTree::spawn(command)
        .map_err(|error| Error::Run(format!("could not spawn contained child: {error}")))
}

#[cfg(not(windows))]
fn spawn_process_tree(command: &mut Command) -> Result<(Child, ProcessTree), Error> {
    configure_process_tree(command);
    let child = command
        .spawn()
        .map_err(|error| Error::Run(format!("could not spawn child: {error}")))?;
    Ok((child, ProcessTree))
}

#[cfg(unix)]
fn configure_process_tree(command: &mut Command) {
    use std::os::unix::process::CommandExt;

    command.process_group(0);
}

#[cfg(not(any(unix, windows)))]
fn configure_process_tree(_command: &mut Command) {}

#[cfg(unix)]
fn terminate_process_tree(child: &mut Child, _process_tree: &ProcessTree) -> String {
    let process_group_kill = i32::try_from(child.id())
        .map_err(|_| format!("child pid {} does not fit pid_t", child.id()))
        .and_then(|process_group| {
            // SAFETY: `process_group` is the positive id assigned to this child
            // before spawn, and SIGKILL requires no Rust-side memory contract.
            let result = unsafe { libc::killpg(process_group, libc::SIGKILL) };
            if result == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error().to_string())
            }
        });
    let direct_kill_fallback = process_group_kill.is_err().then(|| child.kill());
    let reap = child.wait();
    format!(
        "process_group_kill={process_group_kill:?}; direct_kill_fallback={direct_kill_fallback:?}; reap={reap:?}"
    )
}

#[cfg(windows)]
fn terminate_process_tree(child: &mut Child, process_tree: &ProcessTree) -> String {
    let job_termination = process_tree.terminate();
    let taskkill_fallback = job_termination.is_err().then(|| run_taskkill(child.id()));
    let direct_kill_fallback = taskkill_fallback
        .as_ref()
        .is_some_and(|taskkill| !taskkill.succeeded)
        .then(|| child.kill());
    let reap = child.wait();
    let taskkill_diagnostics = taskkill_fallback
        .map(|taskkill| taskkill.diagnostics)
        .unwrap_or_else(|| "not_needed".to_owned());
    format!(
        "job_termination={job_termination:?}; taskkill_fallback={taskkill_diagnostics}; direct_kill_fallback={direct_kill_fallback:?}; reap={reap:?}"
    )
}

#[cfg(windows)]
struct TaskkillResult {
    succeeded: bool,
    diagnostics: String,
}

#[cfg(windows)]
fn run_taskkill(pid: u32) -> TaskkillResult {
    let pid = pid.to_string();
    let mut command = Command::new("taskkill.exe");
    command
        .args(["/PID", pid.as_str(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut taskkill = match command.spawn() {
        Ok(taskkill) => taskkill,
        Err(error) => {
            return TaskkillResult {
                succeeded: false,
                diagnostics: format!("spawn_error={error}"),
            };
        }
    };
    let started = Instant::now();
    loop {
        match taskkill.try_wait() {
            Ok(Some(status)) => {
                return TaskkillResult {
                    succeeded: status.success(),
                    diagnostics: format!("status={status}"),
                };
            }
            Ok(None) if started.elapsed() >= TASKKILL_TIMEOUT => {
                let kill = taskkill.kill();
                let reap = taskkill.wait();
                return TaskkillResult {
                    succeeded: false,
                    diagnostics: format!(
                        "timeout_ms={}; kill={kill:?}; reap={reap:?}",
                        TASKKILL_TIMEOUT.as_millis()
                    ),
                };
            }
            Ok(None) => std::thread::sleep(POLL_INTERVAL),
            Err(error) => {
                let kill = taskkill.kill();
                let reap = taskkill.wait();
                return TaskkillResult {
                    succeeded: false,
                    diagnostics: format!("poll_error={error}; kill={kill:?}; reap={reap:?}"),
                };
            }
        }
    }
}

#[cfg(not(any(unix, windows)))]
fn terminate_process_tree(child: &mut Child, _process_tree: &ProcessTree) -> String {
    let direct_kill = child.kill();
    let reap = child.wait();
    format!("direct_kill={direct_kill:?}; reap={reap:?}")
}

fn finished_output(
    capture: &CaptureDirectory,
    label: &str,
    status: ExitStatus,
) -> Result<Output, Error> {
    let (stdout, stderr) = capture
        .read()
        .map_err(|error| Error::Run(format!("{label}: read child output: {error}")))?;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn child_failure(
    label: &str,
    reason: &str,
    captured: std::io::Result<(Vec<u8>, Vec<u8>)>,
) -> String {
    match captured {
        Ok((stdout, stderr)) => format!(
            "{label} {reason}\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        ),
        Err(error) => format!("{label} {reason}; captured output unavailable: {error}"),
    }
}
