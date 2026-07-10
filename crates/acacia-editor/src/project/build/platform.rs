use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::process::{isolate_process_group, BuildCancelHandle};

// ---------------------------------------------------------------------------
// Platform builds (File > Build...): shell out to the `acacia` CLI, streaming
// its output into the editor's Tasks + Console panels. The editor cannot drive
// the build pipeline in-process: `acacia-cli` depends on `acacia-editor` for its
// `acacia editor` subcommand, so a reverse dependency would cycle.
// ---------------------------------------------------------------------------

/// Parameters for a background platform build, prepared on the UI thread and
/// consumed by the worker. Mirrors `BuildScriptsParams`.
#[derive(Clone, Debug)]
pub struct PlatformBuildParams {
    /// Absolute path to the open project's root directory.
    pub project_dir: PathBuf,
    /// Resolved path to the `acacia` CLI binary to invoke.
    pub acacia_bin: PathBuf,
    /// CLI target token, e.g. `macos`, `web`, `android`, `ios`, `ios-sim`.
    pub target: String,
    /// CLI profile token: `dev` or `release`.
    pub profile: String,
    /// When true, invoke `acacia run` (build + deploy + launch) instead of
    /// `acacia build`. Only Android supports run today; the UI gates this.
    pub run: bool,
}

/// Successful platform-build outcome, summarised for the completion console line.
#[derive(Clone, Debug)]
pub struct PlatformBuildSummary {
    /// Human-readable "<verb> <target> (<profile>)" describing what was built.
    pub label: String,
}

/// Why a platform build did not succeed. Kept separate from `EditorProjectError`
/// so the platform-build path owns its own errors.
#[derive(Debug)]
pub enum PlatformBuildError {
    /// No project is open.
    NoOpenProject,
    /// The `acacia` CLI binary could not be located.
    CliNotFound(String),
    /// The CLI process could not be spawned.
    Spawn(String),
    /// The build was cancelled via the shared cancel handle.
    Cancelled,
    /// The CLI exited non-zero.
    Failed { code: Option<i32> },
}

impl std::fmt::Display for PlatformBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoOpenProject => write!(f, "No project is open."),
            Self::CliNotFound(detail) => write!(f, "{detail}"),
            Self::Spawn(detail) => write!(f, "Could not launch the acacia CLI: {detail}"),
            Self::Cancelled => write!(f, "Build cancelled."),
            Self::Failed { code: Some(code) } => {
                write!(f, "Build failed (acacia exited with code {code}).")
            }
            Self::Failed { code: None } => write!(f, "Build failed."),
        }
    }
}

impl std::error::Error for PlatformBuildError {}

/// Validate the request and resolve the `acacia` binary on the UI thread, before
/// any worker is spawned, so a missing project or CLI surfaces in the Build window
/// rather than as a failed job.
pub fn prepare_platform_build_params(
    project_path: &str,
    target: &str,
    profile: &str,
    run: bool,
) -> Result<PlatformBuildParams, PlatformBuildError> {
    if project_path.is_empty() {
        return Err(PlatformBuildError::NoOpenProject);
    }
    let acacia_bin = resolve_acacia_binary()?;
    Ok(PlatformBuildParams {
        project_dir: PathBuf::from(project_path),
        acacia_bin,
        target: target.to_string(),
        profile: profile.to_string(),
        run,
    })
}

/// The bundled full-CLI binary name to look for as a sibling of the running
/// editor, per the staged layouts. On macOS the sibling named `acacia` is the
/// *launcher* (CFBundleExecutable), so the full CLI is staged as `acacia-cli`;
/// resolving `acacia` there would open a launcher window instead of building.
/// On Linux `bin/acacia` is the real CLI, and on Windows the sibling `acacia.exe`.
fn bundled_cli_sibling_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "acacia-cli"
    } else if cfg!(windows) {
        "acacia.exe"
    } else {
        "acacia"
    }
}

/// The `acacia` CLI name to look for on `PATH` for developer runs not launched
/// from a bundle: a `cargo build -p acacia-cli` / `cargo install`ed CLI is
/// always named `acacia` (`acacia.exe` on Windows), never `acacia-cli`.
fn path_cli_name() -> &'static str {
    if cfg!(windows) {
        "acacia.exe"
    } else {
        "acacia"
    }
}

/// Resolve the bundled CLI as a sibling of `exe_dir`, looking only for `name`.
/// Split from [`resolve_acacia_binary`] so both staged layouts are unit-testable
/// with temp dirs regardless of the host platform.
fn resolve_sibling_cli_named(exe_dir: &Path, name: &str) -> Option<PathBuf> {
    let candidate = exe_dir.join(name);
    candidate.is_file().then_some(candidate)
}

/// Resolve the bundled CLI as a sibling of `exe_dir` using the platform's staged
/// layout: `acacia-cli` on macOS (the sibling `acacia` there is the launcher),
/// `acacia` on Linux, `acacia.exe` on Windows.
fn resolve_sibling_cli(exe_dir: &Path) -> Option<PathBuf> {
    resolve_sibling_cli_named(exe_dir, bundled_cli_sibling_name())
}

/// Locate the `acacia` CLI: prefer the bundled CLI sitting next to the running
/// editor (bundle-layout-aware — see [`bundled_cli_sibling_name`]), then fall
/// back to an `acacia` on `PATH` for developer runs.
fn resolve_acacia_binary() -> Result<PathBuf, PlatformBuildError> {
    // Do NOT canonicalize current_exe(): on macOS it reports the unresolved
    // in-.app symlink path, so walking siblings from there stays inside the
    // bundle's Contents/MacOS. Canonicalizing would escape to the real binary's
    // build location and miss the staged `acacia-cli`.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if let Some(cli) = resolve_sibling_cli(dir) {
                return Ok(cli);
            }
        }
    }
    if let Some(path) = which_on_path(path_cli_name()) {
        return Ok(path);
    }
    Err(PlatformBuildError::CliNotFound(
        "could not find the `acacia` CLI (looked next to the editor and on PATH); \
         build it with `cargo build -p acacia-cli` or install it with \
         `cargo install --path crates/acacia-cli`"
            .to_string(),
    ))
}

/// Minimal `which`: the first `PATH` entry containing an executable file `name`.
pub(in crate::project) fn which_on_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).find_map(|dir| {
        let candidate = dir.join(name);
        candidate.is_file().then_some(candidate)
    })
}

/// Run `acacia build` (or `acacia run`) for the requested target/profile, streaming
/// each output line to `on_line` as it arrives and killing the child if `cancel`
/// is tripped. Safe to call on a background thread; the success summary is returned
/// for the UI thread to log and resolve the job.
pub fn run_platform_build_blocking(
    params: &PlatformBuildParams,
    cancel: &BuildCancelHandle,
    on_line: impl FnMut(String),
) -> Result<PlatformBuildSummary, PlatformBuildError> {
    if cancel.is_cancelled() {
        return Err(PlatformBuildError::Cancelled);
    }
    let subcommand = if params.run { "run" } else { "build" };
    let mut command = Command::new(&params.acacia_bin);
    command
        .arg(subcommand)
        .arg("--project")
        .arg(&params.project_dir)
        .arg("--target")
        .arg(&params.target)
        .arg("--profile")
        .arg(&params.profile)
        .current_dir(&params.project_dir);

    let status = run_streaming_command(command, cancel, on_line)?;
    if !status.success() {
        return Err(PlatformBuildError::Failed {
            code: status.code(),
        });
    }
    let verb = if params.run { "ran" } else { "built" };
    Ok(PlatformBuildSummary {
        label: format!("{verb} {} ({})", params.target, params.profile),
    })
}

/// Spawn `command`, park its child in `cancel` so the UI thread can kill it, and
/// stream its merged stdout+stderr to `on_line` line-by-line until it exits.
pub(in crate::project) fn run_streaming_command(
    mut command: Command,
    cancel: &BuildCancelHandle,
    mut on_line: impl FnMut(String),
) -> Result<std::process::ExitStatus, PlatformBuildError> {
    if cancel.is_cancelled() {
        return Err(PlatformBuildError::Cancelled);
    }

    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    isolate_process_group(&mut command);
    let mut child = command
        .spawn()
        .map_err(|err| PlatformBuildError::Spawn(err.to_string()))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    cancel
        .park(child)
        .map_err(|err| PlatformBuildError::Spawn(err.to_string()))?;

    let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
    let out_tx = line_tx.clone();
    let stdout_reader = std::thread::spawn(move || stream_pipe_lines(stdout_pipe, out_tx));
    let stderr_reader = std::thread::spawn(move || stream_pipe_lines(stderr_pipe, line_tx));

    let status = loop {
        while let Ok(line) = line_rx.try_recv() {
            on_line(line);
        }
        let exited = {
            let mut guard = cancel
                .child
                .lock()
                .map_err(|_| PlatformBuildError::Spawn("cancel handle poisoned".to_string()))?;
            match guard.as_mut() {
                Some(child) => child
                    .try_wait()
                    .map_err(|err| PlatformBuildError::Spawn(err.to_string()))?,
                None => None,
            }
        };
        if let Some(status) = exited {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    };

    let _ = cancel.unpark();
    // A grandchild can inherit the pipe write-end and hold it open (notably adb),
    // so bounded-wait instead of an unconditional reader join.
    let reader_deadline = std::time::Duration::from_secs(2);
    let reader_start = std::time::Instant::now();
    while (!stdout_reader.is_finished() || !stderr_reader.is_finished())
        && reader_start.elapsed() < reader_deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    if stdout_reader.is_finished() {
        let _ = stdout_reader.join();
    }
    if stderr_reader.is_finished() {
        let _ = stderr_reader.join();
    }
    while let Ok(line) = line_rx.try_recv() {
        on_line(line);
    }

    if cancel.is_cancelled() {
        return Err(PlatformBuildError::Cancelled);
    }
    Ok(status)
}

/// Read a child pipe line-by-line, forwarding each line over `tx`. Stops on EOF,
/// any read error, or once the receiver is gone.
fn stream_pipe_lines<R: std::io::Read>(pipe: Option<R>, tx: std::sync::mpsc::Sender<String>) {
    use std::io::BufRead;
    if let Some(pipe) = pipe {
        let reader = std::io::BufReader::new(pipe);
        for line in reader.lines() {
            match line {
                Ok(line) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// macOS Contents/MacOS staging: `acacia` is the launcher, `acacia-cli` the
    /// full CLI. Resolving the bundled-CLI name picks the CLI, never the launcher.
    #[test]
    fn resolve_sibling_named_prefers_the_cli_over_the_launcher() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        std::fs::write(dir.join("acacia"), b"launcher").unwrap();
        std::fs::write(dir.join("acacia-cli"), b"cli").unwrap();

        assert_eq!(
            resolve_sibling_cli_named(dir, "acacia-cli"),
            Some(dir.join("acacia-cli"))
        );
    }

    /// Linux bin/ staging: the sibling `acacia` is the real CLI.
    #[test]
    fn resolve_sibling_named_uses_acacia_for_the_linux_layout() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        std::fs::write(dir.join("acacia"), b"cli").unwrap();

        assert_eq!(
            resolve_sibling_cli_named(dir, "acacia"),
            Some(dir.join("acacia"))
        );
    }

    /// Dev runs are not launched from a staged layout: no sibling CLI exists, so
    /// sibling resolution declines and the caller falls back to `PATH`.
    #[test]
    fn resolve_sibling_named_declines_when_absent() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(resolve_sibling_cli_named(temp.path(), "acacia-cli"), None);
        assert_eq!(resolve_sibling_cli_named(temp.path(), "acacia"), None);
    }

    /// The bundled-CLI sibling name tracks the staged layout per platform.
    #[test]
    fn bundled_cli_sibling_name_matches_the_staged_layout() {
        let name = bundled_cli_sibling_name();
        if cfg!(target_os = "macos") {
            assert_eq!(name, "acacia-cli");
        } else if cfg!(windows) {
            assert_eq!(name, "acacia.exe");
        } else {
            assert_eq!(name, "acacia");
        }
    }

    /// On macOS the platform resolver picks the bundled `acacia-cli` even though
    /// the launcher `acacia` sits right beside it.
    #[cfg(target_os = "macos")]
    #[test]
    fn resolve_sibling_on_macos_bundle_picks_the_cli() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        std::fs::write(dir.join("acacia"), b"launcher").unwrap();
        std::fs::write(dir.join("acacia-cli"), b"cli").unwrap();

        assert_eq!(resolve_sibling_cli(dir), Some(dir.join("acacia-cli")));
    }

    /// On macOS a lone `acacia` sibling is the launcher and must never be used as
    /// the CLI: the platform resolver declines so the caller falls back to `PATH`.
    #[cfg(target_os = "macos")]
    #[test]
    fn resolve_sibling_on_macos_ignores_a_lone_launcher() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        std::fs::write(dir.join("acacia"), b"launcher").unwrap();

        assert_eq!(resolve_sibling_cli(dir), None);
    }

    /// On Linux the platform resolver picks the sibling `acacia` from bin/.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn resolve_sibling_on_linux_bin_picks_acacia() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        std::fs::write(dir.join("acacia"), b"cli").unwrap();

        assert_eq!(resolve_sibling_cli(dir), Some(dir.join("acacia")));
    }
}
