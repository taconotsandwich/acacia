use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_project::{manifest::ProjectManifest, scaffold};

use crate::state::{EditorState, ScriptBehaviorEntry};

use super::{
    descriptor_status_console, load_script_behavior_manifest, EditorProjectError,
    EDITOR_SCRIPT_OUTPUT_DIR,
};

pub(super) struct EditorDotnetTools {
    pub(super) engine_paths: scaffold::EnginePaths,
    pub(super) field_scanner_dll: Option<PathBuf>,
    pub(super) source: EditorDotnetToolSource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum EditorDotnetToolSource {
    ExplicitEngineDir,
    AppBundle,
    Workspace,
}

impl EditorDotnetTools {
    pub(super) fn can_rebuild_workspace_projects(&self) -> bool {
        self.source == EditorDotnetToolSource::Workspace
    }
}

/// Options for a player (game) build, mapped onto the `acacia build` CLI flags.
#[derive(Debug, Clone)]
pub struct PlayerBuildOptions {
    /// Build profile: `dev` or `release`.
    pub profile: String,
    /// Target platform (e.g. `linux`, `windows`, `web`); `None` builds for host.
    pub target: Option<String>,
    /// Build a headless / server target.
    pub headless: bool,
}

impl Default for PlayerBuildOptions {
    fn default() -> Self {
        Self {
            profile: "dev".to_string(),
            target: None,
            headless: false,
        }
    }
}

/// Build the `acacia build` argument vector for `project_dir`. Split out from the
/// subprocess launch so the flag wiring is unit-testable without spawning a
/// (multi-minute) native build.
pub fn player_build_args(project_dir: &str, options: &PlayerBuildOptions) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "--project".to_string(),
        project_dir.to_string(),
        "--profile".to_string(),
        options.profile.clone(),
    ];
    if let Some(target) = &options.target {
        args.push("--target".to_string());
        args.push(target.clone());
    }
    if options.headless {
        args.push("--headless".to_string());
    }
    args
}

/// Build a runnable player (game) for the open project by invoking the existing
/// `acacia build` pipeline as a subprocess — the same way [`build_project_scripts`]
/// shells out to `dotnet`. The editor binary *is* the `acacia` CLI, so it
/// self-invokes via `current_exe`. Returns the last line of the build's log
/// (which carries `build output: <dir>`), or the captured failure output.
pub fn build_project_player(
    state: &EditorState,
    options: &PlayerBuildOptions,
) -> Result<String, EditorProjectError> {
    if state.project_path().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    let exe = std::env::current_exe()
        .map_err(|err| EditorProjectError::PlayerBuildUnavailable(err.to_string()))?;
    let args = player_build_args(state.project_path(), options);
    let output = Command::new(&exe)
        .args(&args)
        .output()
        .map_err(|err| EditorProjectError::PlayerBuildUnavailable(err.to_string()))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        let summary = stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("player build complete")
            .to_string();
        Ok(summary)
    } else {
        Err(EditorProjectError::PlayerBuildFailed(
            stderr.trim().to_string(),
        ))
    }
}

/// Everything the blocking script build needs, gathered on the UI thread so the
/// off-thread [`run_build_scripts_blocking`] never touches `EditorState`. The only
/// state input to a script build is the open project's directory, so this is just
/// that path — but keeping it in a struct lets the worker carry it across the
/// thread boundary by value and leaves room to grow without re-threading callers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuildScriptsParams {
    /// Absolute path to the open project's root directory.
    pub project_dir: PathBuf,
}

/// What a successful blocking build produced, to be applied back into
/// [`EditorState`] on the UI thread by [`EditorService::apply_script_build_result`].
/// Carries the data the old in-line body wrote to state — the console message,
/// the discovered script behaviors, and the output directory (for callers that
/// want it as a value) — so applying it is pure state mutation with no I/O.
#[derive(Clone, Debug, PartialEq)]
pub struct BuildOutcome {
    /// Directory the compiled scripts and behavior manifest were written to.
    pub output_dir: PathBuf,
    /// The compiled script behaviors discovered from the freshly built manifest.
    pub behaviors: Vec<ScriptBehaviorEntry>,
    /// The informational console line the build reports on success.
    pub info_message: String,
    /// A console warning to surface alongside the success line when the build
    /// produced behaviours but no usable script-field descriptors (the descriptor
    /// manifest is missing or broken), so the inspector will show header-only
    /// scripts. `None` when descriptors loaded cleanly or there is nothing to flag.
    pub descriptor_warning: Option<String>,
}

/// Gather the [`BuildScriptsParams`] for the open project. Pure with respect to
/// the project path: it only validates that a project is open (a non-empty path),
/// so it can run on the UI thread before handing the params to a build thread.
/// Anything the blocking run derives from the project dir (manifest, csproj,
/// output dir) is resolved inside [`run_build_scripts_blocking`], off-thread.
pub fn prepare_build_scripts_params(
    project_path: &str,
) -> Result<BuildScriptsParams, EditorProjectError> {
    if project_path.is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    Ok(BuildScriptsParams {
        project_dir: PathBuf::from(project_path),
    })
}

/// Cooperative + forceful cancellation handle for a running script build,
/// shared between the build worker thread (which polls it) and the UI side
/// (which trips it when the user clicks Cancel in the Tasks panel).
///
/// # Kill design
///
/// The build runs several external processes in sequence (`dotnet build`, then
/// the field-scanner's `dotnet run`). Cancellation has two prongs that together
/// stop the build promptly without leaking a runaway child:
///
/// 1. **`requested`** — an `AtomicBool` the worker checks *between* stages (and
///    before launching the next process), so a cancel that lands while no child
///    is live still aborts before more work starts.
/// 2. **`child`** — the currently-live [`Child`] is parked in a shared slot for
///    the duration of each external command. [`Self::cancel`] sets `requested`
///    and calls `child.kill()` on whatever is parked, so a cancel that lands
///    mid-`dotnet build` terminates that process immediately rather than waiting
///    for it to finish.
///
/// `Child::wait_with_output()` *consumes* the child, which would make it
/// impossible to also keep it reachable from the canceller. So the worker does
/// not use `wait_with_output`: [`run_cancellable_command`] parks the `Child` in
/// the slot, drains its piped stdout/stderr on helper threads (avoiding a
/// pipe-buffer deadlock), and polls `try_wait()` — leaving the `Child` in the
/// slot, killable by another thread, until it exits. std alone gives us
/// everything needed; no extra dependency.
///
/// A killed `dotnet build` may leave partial output in the script output dir.
/// We deliberately do not stage output through a temp dir: MSBuild is tolerant
/// of interrupted builds (the next build re-resolves and overwrites), and the
/// cancelled result is never applied to editor state, so a partial tree is
/// inert until the user runs another build.
#[derive(Clone, Debug, Default)]
pub struct BuildCancelHandle {
    requested: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl BuildCancelHandle {
    /// Fresh handle for a build that has not been cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether cancellation has been requested. The worker checks this between
    /// stages to abort before launching the next external process.
    pub fn is_cancelled(&self) -> bool {
        self.requested.load(Ordering::SeqCst)
    }

    /// Trip the handle: mark cancellation requested and kill the live child (if
    /// any). Safe to call from a thread other than the worker, and idempotent.
    pub fn cancel(&self) {
        self.requested.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock() {
            if let Some(child) = guard.as_mut() {
                // Kill the whole process group first so the CLI's grandchildren
                // (dotnet/gradle/xcodebuild) die too, not just `acacia`. The
                // child was spawned as its own group leader (pgid == pid), so the
                // negative-pid signal targets exactly that group, never the
                // editor's own. (A grandchild that fully daemonizes -- e.g. the
                // adb server -- escapes, which is inherent to Unix.)
                kill_process_group(child.id());
                // Then the direct child, for std's reaping bookkeeping and as the
                // fallback on platforms without process-group kill. Best effort:
                // an already-exited child errors harmlessly.
                let _ = child.kill();
            }
        }
    }

    /// Park `child` in the shared slot so [`Self::cancel`] can reach it, taking
    /// out (and dropping, killing) any stale child first. Returns an error only
    /// if the mutex is poisoned, which we surface as a build failure.
    fn park(&self, child: Child) -> Result<(), EditorProjectError> {
        let mut guard = self
            .child
            .lock()
            .map_err(|_| EditorProjectError::DotnetUnavailable("cancel handle poisoned".into()))?;
        *guard = Some(child);
        // Close the spawn->park TOCTOU: a cancel() that landed in the window
        // between spawn and this call saw an empty slot and skipped the kill,
        // leaving a live child nothing would ever stop. cancel() and park() both
        // serialize on this mutex, so honoring an already-requested cancel here
        // is race-free -- either we kill now, or cancel() runs after us and finds
        // the child in the slot.
        if self.requested.load(Ordering::SeqCst) {
            if let Some(child) = guard.as_mut() {
                kill_process_group(child.id());
                let _ = child.kill();
            }
        }
        Ok(())
    }

    /// Remove the parked child from the slot (after it has exited), so a later
    /// cancel does not try to kill a reaped process.
    fn unpark(&self) -> Option<Child> {
        self.child.lock().ok().and_then(|mut guard| guard.take())
    }
}

/// Put a build child in its own process group (Unix) before spawn, so [`cancel`]
/// can signal the whole tree -- the CLI's grandchildren, not just `acacia` --
/// with one negative-pid kill. `process_group(0)` makes the child a group leader
/// (pgid == pid). No-op on non-Unix.
///
/// [`cancel`]: BuildCancelHandle::cancel
fn isolate_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    {
        let _ = command;
    }
}

/// Best-effort `SIGKILL` of the process group led by `pid` (Unix). The child is
/// spawned via [`isolate_process_group`], so its pgid equals its pid and `-pid`
/// targets that group. Harmless if the group is already gone (`ESRCH`). No-op on
/// non-Unix.
fn kill_process_group(pid: u32) {
    #[cfg(unix)]
    {
        // SAFETY: `kill(2)` with a negative pid signals a process group. The pid
        // is our own build child's -- a fresh group leader from
        // isolate_process_group -- so this can only reach that group.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
    }
}

/// Spawn `command` with piped stdout/stderr, park its child in `cancel` so the
/// UI thread can kill it, drain the pipes on helper threads, and poll until it
/// exits. Returns the captured [`Output`], or [`EditorProjectError::BuildCancelled`]
/// if the handle was tripped (the child is killed and reaped before returning).
///
/// This is the cancellable replacement for `Command::output()`; it keeps the
/// same capture semantics (full stdout/stderr collected) while leaving the
/// `Child` reachable from another thread for the kill path.
pub(super) fn run_cancellable_command(
    mut command: Command,
    cancel: &BuildCancelHandle,
    spawn_err: impl Fn(std::io::Error) -> EditorProjectError,
) -> Result<Output, EditorProjectError> {
    // A cancel that already landed before we spawn anything: abort now so we do
    // not launch a process we are about to kill.
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }

    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    // Own group so cancel() can kill the whole tree (see isolate_process_group).
    isolate_process_group(&mut command);
    let mut child = command.spawn().map_err(&spawn_err)?;

    // Take the pipe ends before parking the child so the reader threads own them
    // independently of the slot; draining concurrently prevents a full pipe
    // buffer from blocking the child (and thus our try_wait loop). The readers
    // append into shared buffers so output stays readable even if we have to
    // detach them on the bounded-join timeout below.
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    cancel.park(child)?;

    let stdout_buf = Arc::new(Mutex::new(Vec::new()));
    let stderr_buf = Arc::new(Mutex::new(Vec::new()));
    let stdout_reader = {
        let sink = Arc::clone(&stdout_buf);
        std::thread::spawn(move || drain_pipe_into(stdout_pipe, sink))
    };
    let stderr_reader = {
        let sink = Arc::clone(&stderr_buf);
        std::thread::spawn(move || drain_pipe_into(stderr_pipe, sink))
    };

    // Poll for exit, leaving the child in the slot so cancel() can kill it.
    let status = loop {
        let exited = {
            let mut guard = cancel.child.lock().map_err(|_| {
                EditorProjectError::DotnetUnavailable("cancel handle poisoned".into())
            })?;
            match guard.as_mut() {
                Some(child) => child.try_wait().map_err(&spawn_err)?,
                // cancel() killed and could not have removed it, but guard against
                // a missing child defensively.
                None => None,
            }
        };
        if let Some(status) = exited {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    };

    // Reap the child out of the slot, then bounded-wait for the readers to hit
    // EOF before collecting output. The child has exited, but a grandchild (e.g.
    // a dotnet build-server node) can inherit the pipe write-end and hold it
    // open, so an unconditional join could wedge this worker. Wait briefly, then
    // read whatever the readers captured; partial output on the timeout path is
    // acceptable (the result is reported either way).
    let _ = cancel.unpark();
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
    let stdout = std::mem::take(&mut *stdout_buf.lock().unwrap_or_else(|err| err.into_inner()));
    let stderr = std::mem::take(&mut *stderr_buf.lock().unwrap_or_else(|err| err.into_inner()));

    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }

    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Read a child pipe to EOF, appending into `sink` as chunks arrive so partial
/// output stays readable if the caller detaches before EOF. Stops on EOF, any
/// read error, a `None` pipe, or a poisoned sink. Runs on a helper thread so the
/// parent never blocks on a full pipe buffer.
fn drain_pipe_into<R: std::io::Read>(pipe: Option<R>, sink: Arc<Mutex<Vec<u8>>>) {
    if let Some(mut pipe) = pipe {
        let mut buf = [0u8; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => match sink.lock() {
                    Ok(mut sink) => sink.extend_from_slice(&buf[..n]),
                    Err(_) => break,
                },
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Platform builds (File > Build...): shell out to the `acacia` CLI, streaming
// its output into the editor's Tasks + Console panels. The editor cannot drive
// the build pipeline in-process -- `acacia-cli` depends on `acacia-editor` (its
// `acacia editor` subcommand), so a reverse dependency would cycle -- so it
// spawns the `acacia` binary and pipes it. Piping is also what lets the 14-step
// build output stream into the Console line-by-line.
// ---------------------------------------------------------------------------

/// Parameters for a background platform build, prepared on the UI thread and
/// consumed by the worker. Mirrors [`BuildScriptsParams`].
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

/// Why a platform build did not succeed. Kept separate from [`EditorProjectError`]
/// (whose vocabulary is dotnet/script-build specific) so the platform-build path
/// owns its own errors.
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

/// Locate the `acacia` CLI: prefer the binary next to the running editor (the same
/// `target/<profile>/` dir in a dev run, the same install dir when installed -- so
/// it matches this editor's build/branch), then fall back to `acacia` on `PATH`.
fn resolve_acacia_binary() -> Result<PathBuf, PlatformBuildError> {
    let exe_name = if cfg!(windows) {
        "acacia.exe"
    } else {
        "acacia"
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    if let Some(path) = which_on_path(exe_name) {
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
pub(super) fn which_on_path(name: &str) -> Option<PathBuf> {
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
/// stream its merged stdout+stderr to `on_line` line-by-line until it exits. The
/// streaming sibling of [`run_cancellable_command`] (which buffers instead).
/// Returns the exit status, or [`PlatformBuildError::Cancelled`] if the handle was
/// tripped (the child is killed and reaped before returning).
pub(super) fn run_streaming_command(
    mut command: Command,
    cancel: &BuildCancelHandle,
    mut on_line: impl FnMut(String),
) -> Result<std::process::ExitStatus, PlatformBuildError> {
    if cancel.is_cancelled() {
        return Err(PlatformBuildError::Cancelled);
    }

    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    // Own group so cancel() can kill the whole tree (see isolate_process_group).
    isolate_process_group(&mut command);
    let mut child = command
        .spawn()
        .map_err(|err| PlatformBuildError::Spawn(err.to_string()))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    cancel
        .park(child)
        .map_err(|err| PlatformBuildError::Spawn(err.to_string()))?;

    // Both pipes feed one channel so lines surface in arrival order and `on_line`
    // need not be `Sync`; reader threads own the pipe ends, draining concurrently
    // so a full pipe buffer cannot block the try_wait loop.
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
    // Bounded wait for a clean EOF instead of an unconditional join. The child
    // has exited and been reaped, but a grandchild can inherit the pipe
    // write-end and hold it open (notably the `adb` daemon `acacia run` forks),
    // so a reader's `lines()` would never see EOF and an unconditional join would
    // wedge this worker forever -- stranding the Tasks job as Running with
    // is_building stuck true. Wait briefly for the readers to drain, then detach
    // them and proceed; the only thing lost on the timeout path is a few trailing
    // log lines from the leaked grandchild. Dropping `line_rx` below makes each
    // detached reader exit on its next send.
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
    // Flush lines that arrived between the final drain and the readers closing.
    while let Ok(line) = line_rx.try_recv() {
        on_line(line);
    }

    if cancel.is_cancelled() {
        return Err(PlatformBuildError::Cancelled);
    }
    Ok(status)
}

/// Read a child pipe line-by-line, forwarding each line over `tx`. Stops on EOF,
/// any read error, or once the receiver is gone. Runs on a helper thread so the
/// worker never blocks on a full pipe buffer.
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

/// Run the blocking C# script build: scaffold/refresh build inputs, shell out to
/// `dotnet build`, run the field scanner, and load the resulting behavior
/// manifest. Takes no `EditorState`, so it is safe to call on a background
/// thread; the success data is returned as a [`BuildOutcome`] for the UI thread
/// to apply via [`EditorService::apply_script_build_result`].
///
/// `cancel` lets the UI abort the build: it is checked between stages and used
/// to kill the live `dotnet` process (see [`BuildCancelHandle`]). A cancelled
/// build returns [`EditorProjectError::BuildCancelled`], distinct from a real
/// failure, so callers can flip the job to `Cancelled` instead of `Failed`.
pub fn run_build_scripts_blocking(
    params: &BuildScriptsParams,
    cancel: &BuildCancelHandle,
) -> Result<BuildOutcome, EditorProjectError> {
    let project_dir = &params.project_dir;
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let manifest = ProjectManifest::load(project_dir)?;
    let package_defines = managed_package_defines_for_manifest(&manifest)?;
    // Raw workspace runs rebuild the editor-side .NET projects before compiling
    // user scripts. Bundled app runs consume the bundled DLLs instead; rebuilding
    // repo-hosted helper projects from an app process runs into macOS document
    // access boundaries and is not part of the packaged editor contract.
    let mut editor_dotnet_tools = resolve_editor_dotnet_tools();
    if editor_dotnet_tools
        .as_ref()
        .is_none_or(EditorDotnetTools::can_rebuild_workspace_projects)
    {
        ensure_source_generator_dll(cancel, project_dir)?;
        ensure_editor_engine_dll(cancel, project_dir)?;
        editor_dotnet_tools = resolve_editor_dotnet_tools();
    }
    refresh_directory_build_props(project_dir, editor_dotnet_tools.as_ref(), &package_defines)?;
    let csproj = scaffold::ensure_csproj(project_dir, &manifest.project.name)?;
    let output_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&output_dir)?;

    let mut command = Command::new("dotnet");
    command
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg("Debug")
        .arg("-o")
        .arg(&output_dir)
        .arg("-p:UseSharedCompilation=false")
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            &package_defines,
        ))
        .current_dir(project_dir)
        .env("PWD", project_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(EditorProjectError::DotnetBuildFailed(format!(
            "stdout: {}; stderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    run_field_scanner(
        &csproj,
        &output_dir,
        &project_dir.join(".acacia-cache/field-scanner/editor"),
        editor_dotnet_tools.as_ref(),
        cancel,
    )?;

    let (behaviors, descriptor_status) = load_script_behavior_manifest(project_dir)?;
    // The scanner just ran and would have failed the build above on a hard
    // descriptor-load error, but a behaviour-without-descriptor mismatch can still
    // slip through (e.g. a partial/older output). Surface it on the success line so
    // the user knows why the freshly built scripts show no inspector fields.
    let descriptor_warning =
        descriptor_status_console(&descriptor_status, !behaviors.is_empty()).map(|(_, msg)| msg);
    Ok(BuildOutcome {
        info_message: format!("C# scripts built to {}.", output_dir.display()),
        output_dir,
        behaviors,
        descriptor_warning,
    })
}

/// Synchronous script build: prepare params from `state`, run the blocking build,
/// and apply the result back into `state`. Reimplemented on top of the split
/// prepare/run/apply trio so the synchronous host route and the background job
/// share one code path with identical behavior. The state writes here mirror
/// [`EditorService::apply_script_build_result`].
pub fn build_project_scripts(state: &mut EditorState) -> Result<(), EditorProjectError> {
    let params = prepare_build_scripts_params(state.project_path())?;
    // The synchronous host route is not user-cancellable; hand it a fresh,
    // never-tripped handle so it behaves exactly as before.
    let outcome = run_build_scripts_blocking(&params, &BuildCancelHandle::new())?;
    state.report_info(outcome.info_message, "scripting");
    if let Some(warning) = outcome.descriptor_warning {
        state.report_warn(warning, "scripting");
    }
    state.set_script_behavior_manifest(outcome.behaviors, None);
    state.mark_scripts_saved();
    Ok(())
}

pub(super) fn write_directory_build_props_if_available(
    project_dir: &Path,
) -> Result<(), EditorProjectError> {
    let Some(paths) = resolve_engine_paths() else {
        return Ok(());
    };
    let manifest = ProjectManifest::load(project_dir)?;
    let package_defines = managed_package_defines_for_manifest(&manifest)?;
    scaffold::generate_directory_build_props(project_dir, &paths, &package_defines)?;
    Ok(())
}

fn refresh_directory_build_props(
    project_dir: &Path,
    tools: Option<&EditorDotnetTools>,
    package_defines: &str,
) -> Result<(), EditorProjectError> {
    if let Some(tools) = tools {
        scaffold::generate_directory_build_props(
            project_dir,
            &tools.engine_paths,
            package_defines,
        )?;
        return Ok(());
    }
    if project_dir.join("Directory.Build.props").exists() {
        return Ok(());
    }
    Err(EditorProjectError::EnginePathsUnavailable)
}

pub(super) fn resolve_engine_paths() -> Option<scaffold::EnginePaths> {
    resolve_editor_dotnet_tools().map(|tools| tools.engine_paths)
}

pub(super) fn managed_package_defines_for_manifest(
    manifest: &ProjectManifest,
) -> Result<String, EditorProjectError> {
    let packages = manifest.resolve_engine_packages()?;
    Ok(acacia_engine_packages::managed_engine_package_defines(
        &packages,
    ))
}

pub(super) fn msbuild_property_arg(name: &str, value: &str) -> String {
    format!("-p:{name}={}", msbuild_escape_property_value(value))
}

fn msbuild_escape_property_value(value: &str) -> String {
    value.replace('%', "%25").replace(';', "%3B")
}

fn resolve_editor_dotnet_tools() -> Option<EditorDotnetTools> {
    let workspace_candidates = workspace_dotnet_tool_candidates();

    if let Ok(dir) = std::env::var("ACACIA_ENGINE_DIR") {
        let mut candidates = vec![PathBuf::from(dir)];
        candidates.extend(workspace_candidates.iter().cloned());
        if let Some(tools) = resolve_editor_dotnet_tools_from_candidates(
            EditorDotnetToolSource::ExplicitEngineDir,
            &candidates,
        ) {
            return Some(tools);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe
            .parent()
            .and_then(Path::parent)
            .map(|path| path.join("lib/dotnet"))
        {
            if let Some(tools) = resolve_editor_dotnet_tools_from_candidates(
                EditorDotnetToolSource::AppBundle,
                &[dir],
            ) {
                return Some(tools);
            }
        }
    }

    if !workspace_candidates.is_empty() {
        return resolve_editor_dotnet_tools_from_candidates(
            EditorDotnetToolSource::Workspace,
            &workspace_candidates,
        );
    }

    None
}

fn workspace_dotnet_tool_candidates() -> Vec<PathBuf> {
    let Some(workspace) = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
    else {
        return Vec::new();
    };
    vec![
        workspace.join("dotnet/Acacia/Engine/bin/Debug/net10.0"),
        workspace.join("dotnet/Acacia/SourceGenerator/bin/Debug/netstandard2.0"),
        workspace.join("dotnet/Acacia/FieldScanner/bin/Debug/net10.0"),
    ]
}

pub(super) fn resolve_editor_dotnet_tools_from_candidates(
    source: EditorDotnetToolSource,
    candidates: &[PathBuf],
) -> Option<EditorDotnetTools> {
    let engine_dll = candidates
        .iter()
        .map(|candidate| candidate.join("Acacia.Engine.dll"))
        .find(|path| path.exists())?;

    let source_generator_dll = candidates.iter().find_map(|candidate| {
        [
            candidate.join("Acacia.SourceGenerator.dll"),
            candidate.join("analyzers/Acacia.SourceGenerator.dll"),
        ]
        .into_iter()
        .find(|path| path.exists())
    });

    let field_scanner_dll = candidates
        .iter()
        .map(|candidate| candidate.join("FieldScanner.dll"))
        .find(|path| path.exists());

    Some(EditorDotnetTools {
        engine_paths: scaffold::EnginePaths {
            engine_dll,
            source_generator_dll,
        },
        field_scanner_dll,
        source,
    })
}

/// Rebuild the Acacia source generator from source so the prebuilt analyzer DLL
/// the script build consumes is up to date.
///
/// The editor's `Directory.Build.props` wires the generator in as a *prebuilt*
/// `<Analyzer Include="…/SourceGenerator/bin/Debug/netstandard2.0/Acacia.SourceGenerator.dll" />`
/// (see `acacia_project::scaffold::generate_directory_build_props`). MSBuild
/// treats that path as an opaque input and never builds the generator's csproj,
/// so an engine-side generator edit leaves a stale DLL emitting the old
/// behaviour-manifest schema. `dotnet build -c Debug` of the csproj rebuilds it
/// into exactly that `Debug/netstandard2.0` output the props file points at; the
/// build is incremental (~1s when already current), so running it every time is
/// cheap. Failures surface in the editor console like any other build failure.
///
/// In an installed/packaged editor with no source checkout the generator csproj
/// is absent — there is nothing to rebuild and the shipped DLL is authoritative,
/// so we skip silently (mirroring the NativeAOT builder's behaviour).
pub(super) fn ensure_source_generator_dll(
    cancel: &BuildCancelHandle,
    working_dir: &Path,
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let workspace = workspace_root();
    let generator_project =
        workspace.join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    if !generator_project.exists() {
        return Ok(());
    }

    let mut command = Command::new("dotnet");
    command
        .arg("build")
        .arg(&generator_project)
        .arg("-c")
        .arg("Debug")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .current_dir(working_dir)
        .env("PWD", working_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::SourceGeneratorBuildFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

/// Rebuild the editor-facing engine DLL so the scripts-native editor output
/// references an `Acacia.Engine.dll` that contains editor-only reload entry
/// points such as `ReloadBridge`.
fn ensure_editor_engine_dll(
    cancel: &BuildCancelHandle,
    working_dir: &Path,
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let workspace = workspace_root();
    let engine_project = workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    if !engine_project.exists() {
        return Ok(());
    }

    let mut command = Command::new("dotnet");
    command
        .arg("build")
        .arg(&engine_project)
        .arg("-c")
        .arg("Debug")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .arg("-p:AcaciaEditor=true")
        .current_dir(working_dir)
        .env("PWD", working_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::EngineBuildFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

fn run_field_scanner(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
    tools: Option<&EditorDotnetTools>,
    cancel: &BuildCancelHandle,
) -> Result<(), EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }
    let assembly = output_dir.join(format!("{}.dll", managed_assembly_name(csproj)));
    if !assembly.exists() {
        return Err(EditorProjectError::DotnetBuildFailed(format!(
            "compiled script assembly {} was not found",
            assembly.display()
        )));
    }

    std::fs::create_dir_all(field_scan_output_dir)?;
    let mut command = Command::new("dotnet");
    if let Some(scanner_dll) = tools.and_then(|tools| tools.field_scanner_dll.as_ref()) {
        command.arg(scanner_dll);
    } else {
        let workspace = workspace_root();
        let scanner_project = workspace.join("dotnet/Acacia/FieldScanner/FieldScanner.csproj");
        if !scanner_project.exists() {
            return Err(EditorProjectError::FieldScannerUnavailable(
                scanner_project.display().to_string(),
            ));
        }
        command
            .arg("run")
            .arg("--project")
            .arg(&scanner_project)
            .arg("--");
    }
    command
        .arg("--assembly")
        .arg(&assembly)
        .arg("--rust-output")
        .arg(field_scan_output_dir)
        .arg("--bin-output")
        .arg(output_dir)
        .current_dir(output_dir)
        .env("PWD", output_dir);
    let output = run_cancellable_command(command, cancel, |err| {
        EditorProjectError::DotnetUnavailable(err.to_string())
    })?;

    if output.status.success() {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(EditorProjectError::FieldScannerFailed(format!(
        "stdout: {}; stderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

fn managed_assembly_name(csproj: &Path) -> String {
    let stem = csproj
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("GameAssembly");
    let Ok(text) = std::fs::read_to_string(csproj) else {
        return stem.to_string();
    };
    let Some(start) = text.find("<AssemblyName>") else {
        return stem.to_string();
    };
    let value_start = start + "<AssemblyName>".len();
    let Some(relative_end) = text[value_start..].find("</AssemblyName>") else {
        return stem.to_string();
    };
    let value = text[value_start..value_start + relative_end].trim();
    if value.is_empty() {
        stem.to_string()
    } else {
        value.to_string()
    }
}

pub(super) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}
