use std::path::PathBuf;
use std::process::{Command, Stdio};

use acacia_paths::install::{InstallLayout, Tool};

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
    /// The same player options the synchronous build route accepts.
    pub options: super::PlayerBuildOptions,
    /// When true, invoke `acacia run` (build + deploy + launch) instead of
    /// `acacia build`. The platform registry gates unsupported targets.
    pub run: bool,
}

/// Successful platform-build outcome, summarised for the completion console line.
#[derive(Clone, Debug)]
pub struct PlatformBuildSummary {
    /// Human-readable "\<verb\> \<target\> (\<profile\>)" describing what was built.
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
    InvalidOptions(String),
    /// The build was cancelled via the shared cancel handle.
    Cancelled,
    /// The CLI exited non-zero.
    Failed {
        code: Option<i32>,
    },
}

impl std::fmt::Display for PlatformBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoOpenProject => write!(f, "No project is open."),
            Self::CliNotFound(detail) => write!(f, "{detail}"),
            Self::Spawn(detail) => write!(f, "Could not launch the acacia CLI: {detail}"),
            Self::InvalidOptions(detail) => write!(f, "{detail}"),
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
        options: super::PlayerBuildOptions {
            target: Some(target.to_string()),
            profile: profile.to_string(),
            ..Default::default()
        },
        run,
    })
}

/// Locate the `acacia` CLI that ships with the running editor. A bundled
/// editor uses only its own bundle's CLI; an editor run from cargo output
/// takes the CLI beside it, then an `acacia` on `PATH`.
pub(super) fn resolve_acacia_binary() -> Result<PathBuf, PlatformBuildError> {
    resolve_acacia_binary_in(InstallLayout::current().as_ref(), || {
        acacia_fs::find_executable(&Tool::Cli.file_name())
    })
}

fn resolve_acacia_binary_in(
    layout: Option<&InstallLayout>,
    on_path: impl FnOnce() -> Option<PathBuf>,
) -> Result<PathBuf, PlatformBuildError> {
    let installed = layout.map(|layout| layout.tool(Tool::Cli));
    if let Some(cli) = installed.as_ref().filter(|cli| cli.is_file()) {
        return Ok(cli.clone());
    }
    if let (Some(InstallLayout::Bundle(_)), Some(cli)) = (layout, &installed) {
        return Err(PlatformBuildError::CliNotFound(format!(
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
    Err(PlatformBuildError::CliNotFound(format!(
        "could not find the `acacia` CLI (looked {looked}); build it with \
         `cargo build -p acacia-cli` or install it with \
         `cargo install --path crates/acacia-cli`"
    )))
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
    let mut args = super::player_build_args(&params.project_dir.to_string_lossy(), &params.options);
    if params.run {
        if params.options.output_path.is_some()
            || params.options.startup_node_asset.is_some()
            || params.options.aot.is_some()
        {
            return Err(PlatformBuildError::InvalidOptions(
                "Run does not accept player profile overrides; build the profile separately."
                    .into(),
            ));
        }
        args[0] = "run".into();
    }
    let mut command = Command::new(&params.acacia_bin);
    command.args(args).current_dir(&params.project_dir);

    let status = run_streaming_command(command, cancel, on_line)?;
    if !status.success() {
        return Err(PlatformBuildError::Failed {
            code: status.code(),
        });
    }
    let verb = if params.run { "ran" } else { "built" };
    Ok(PlatformBuildSummary {
        label: format!(
            "{verb} {} ({})",
            params.options.target.as_deref().unwrap_or("host"),
            params.options.profile
        ),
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
#[path = "../../tests/project/build/platform/mod.rs"]
mod tests;

#[cfg(all(test, unix))]
mod profile_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn platform_build_passes_profile_overrides_to_the_cli() {
        let root = tempfile::tempdir().unwrap();
        let cli = root.path().join("cli");
        std::fs::write(&cli, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        let params = PlatformBuildParams {
            project_dir: root.path().into(),
            acacia_bin: cli,
            options: super::super::PlayerBuildOptions {
                profile: "release".into(),
                target: Some("linux".into()),
                output_path: Some("artifacts/player".into()),
                startup_node_asset: Some("assets/start.acacia".into()),
                aot: Some(true),
                ..Default::default()
            },
            run: false,
        };
        let mut lines = Vec::new();
        run_platform_build_blocking(&params, &BuildCancelHandle::new(), |line| lines.push(line))
            .unwrap();
        assert_eq!(
            lines,
            super::super::player_build_args(&root.path().to_string_lossy(), &params.options)
        );
        let mut run = params;
        run.run = true;
        assert!(matches!(
            run_platform_build_blocking(&run, &BuildCancelHandle::new(), |_| {}),
            Err(PlatformBuildError::InvalidOptions(_))
        ));
    }
}
