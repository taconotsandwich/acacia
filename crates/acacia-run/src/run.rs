//! `acacia run` -- build a project for a target, deploy it to a connected
//! device/emulator or browser, and launch it.
//!
//! Android assembles the debug APK from the Gradle project that `acacia build
//! --target android` emits, installs it over `adb`, and starts the
//! `NativeActivity`. iOS Simulator builds the generated Xcode project, installs
//! the `.app` with `simctl`, and launches it. Web serves the generated browser
//! bundle on localhost. Desktop targets launch the packaged application.
//!
//! `acacia run --plan` launches every instance of a Play plan together.

use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use acacia_asset::RuntimeRole;
use acacia_build::{BuildError, BuildOptions, BuildPaths, EnvOverrides, cmd_build_with_options};
use acacia_build::{BuildProfile, TargetPlatform};
use acacia_inspection::{ENV_INSPECT_TOKEN, InspectToken, parse_inspect_arg};
use acacia_process_supervisor::{ProcessContainment, ProcessSpawnError, child_has_exited};
use acacia_project::{manifest::ProjectManifest, play_plan::InstanceTarget};
use acacia_web_bundle_server::HeadlessBrowser;
use wait_timeout::ChildExt;

use crate::error::RunError;

mod android;
mod browser;
mod desktop;
mod ios;
mod plan;
mod web;
mod web_relay;

pub use plan::companions::{CompanionEvent, CompanionLaunch, CompanionPlan, Companions, GameBuilds};

use android::run_android;
use ios::run_ios_simulator;
#[cfg(test)]
use ios::{SimctlDevice, parse_simctl_devices};

/// How long a run waits for its app before it looks at its cancellation again.
const CANCELLATION_POLL: Duration = Duration::from_millis(100);

/// How long a run that ends leaves its server to end by itself. The Ctrl-C of a
/// terminal reaches the server of a server run as well, and the servers and
/// headless clients of a plan are asked to stop, so that each shuts down in
/// order.
const SERVER_SHUTDOWN: Duration = Duration::from_secs(5);

/// How `cmd_run` launches what it built.
#[derive(Clone, Debug)]
pub struct RunOptions<'a> {
    /// Stop the app after this many seconds, and fail if it ended before them.
    pub smoke_seconds: Option<u64>,
    /// The local port a Web run serves on.
    pub web_port: Option<u16>,
    /// Open the default browser on a Web run.
    pub open_browser: bool,
    /// The address the app's remote inspection listens on.
    pub inspect: Option<&'a str>,
    /// Ends the run once set.
    pub cancellation: Arc<AtomicBool>,
}

/// Resolved remote inspection listener address and 256-bit bearer token for `acacia run --inspect`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RunInspectConfig {
    pub(crate) listen_addr: SocketAddr,
    pub(crate) token: InspectToken,
}

impl RunInspectConfig {
    pub(crate) fn resolve(inspect: Option<&str>) -> Result<Option<Self>, RunError> {
        let Some(spec) = inspect else {
            return Ok(None);
        };
        let listen_addr = parse_inspect_arg(Some(spec))?;
        let token = match std::env::var(ENV_INSPECT_TOKEN) {
            Ok(hex) if !hex.trim().is_empty() => InspectToken::from_hex(&hex)?,
            _ => InspectToken::generate(),
        };
        Ok(Some(Self { listen_addr, token }))
    }
}

pub fn cmd_run(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    options: RunOptions,
) -> Result<(), RunError> {
    let RunOptions {
        smoke_seconds,
        web_port,
        open_browser,
        inspect,
        cancellation,
    } = options;
    let smoke = smoke_duration(smoke_seconds)?;
    let inspect = RunInspectConfig::resolve(inspect)?;
    if target != TargetPlatform::Web && (web_port.is_some() || !open_browser) {
        return Err(RunError::WebOnlyFlags);
    }
    match target {
        TargetPlatform::Android => run_android(project_dir, profile, smoke, inspect.as_ref(), &cancellation),
        TargetPlatform::IosSimulator => run_ios_simulator(project_dir, profile, smoke, inspect.as_ref(), &cancellation),
        TargetPlatform::Web => web::run_web(
            project_dir,
            profile,
            smoke,
            web_port,
            open_browser,
            inspect,
            &cancellation,
        ),
        target if target.supports_server_build() => {
            desktop::run_desktop(project_dir, profile, target, smoke, inspect.as_ref(), &cancellation)
        }
        other => Err(RunError::UnsupportedTarget { target: other }),
    }
}

pub fn cmd_run_server(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    overrides: EnvOverrides,
    inspect: Option<&str>,
    cancellation: Arc<AtomicBool>,
) -> Result<(), RunError> {
    let executable = build_server(project_dir, profile, target, overrides, &cancellation)?;
    run_server_executable(&executable, inspect, &cancellation)
}

/// Run every instance of the project's Play plan `plan` until the plan ends: a
/// native one as a process of its own on this host, which `target` names, and a
/// web one as a page in the default browser, or in a browser of its own without
/// a window if its view is headless.
pub fn cmd_run_plan(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    plan: &str,
    overrides: EnvOverrides,
    smoke_seconds: Option<u64>,
    cancellation: Arc<AtomicBool>,
) -> Result<(), RunError> {
    let smoke = smoke_duration(smoke_seconds)?;
    let plan = plan::resolve_plan(&ProjectManifest::load(project_dir)?, plan)?;
    let headless_browser = plan::headless_browser(&plan, HeadlessBrowser::locate)?;
    let launches = plan::build_roles(&plan, |role, runs_on| {
        build_game(project_dir, profile, target, &overrides, &cancellation, role, runs_on)
    })?;
    let output = plan::supervisor::Output {
        stdout: &mut io::stdout(),
        stderr: &mut io::stderr(),
    };
    plan::supervisor::supervise(
        &launches,
        &browser::open_page,
        headless_browser.as_deref(),
        smoke,
        &cancellation,
        SERVER_SHUTDOWN,
        output,
    )
}

/// Build what the instances of a plan with this role and target run: an
/// executable of `target`, which names this host, or a Web bundle.
fn build_game(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    overrides: &EnvOverrides,
    cancellation: &Arc<AtomicBool>,
    role: RuntimeRole,
    runs_on: InstanceTarget,
) -> Result<PathBuf, RunError> {
    match (role, runs_on) {
        (RuntimeRole::Client, InstanceTarget::Web) => web::build_bundle(project_dir, profile, cancellation),
        (RuntimeRole::Client, InstanceTarget::Native) => {
            desktop::build_player(project_dir, profile, target, cancellation)
        }
        (RuntimeRole::Server, _) => build_server(project_dir, profile, target, overrides.clone(), cancellation),
    }
}

/// Build the server of `target`, until the run is cancelled, and find its
/// executable. A target this host cannot run fails before the build.
fn build_server(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    overrides: EnvOverrides,
    cancellation: &Arc<AtomicBool>,
) -> Result<PathBuf, RunError> {
    if !target.supports_server_build() {
        return Err(RunError::ServerUnsupportedTarget { target });
    }
    if !server_target_runs_on_host(target) {
        let target_arch = target
            .fixed_architecture()
            .expect("detected host platforms have a fixed architecture");
        return Err(RunError::ServerHostMismatch {
            target,
            target_arch,
            host_arch: std::env::consts::ARCH,
        });
    }

    let options = BuildOptions {
        overrides,
        cancellation: Some(Arc::clone(cancellation)),
        ..Default::default()
    };
    let paths = cmd_build_with_options(project_dir, profile, target, RuntimeRole::Server, options)?;
    paths
        .linked_executable()
        .ok_or(RunError::ServerExecutableUnavailable { target })
}

fn run_server_executable(executable: &Path, inspect: Option<&str>, cancellation: &AtomicBool) -> Result<(), RunError> {
    if !executable.is_file() {
        return Err(RunError::ServerExecutableNotStaged {
            path: executable.to_path_buf(),
        });
    }

    eprintln!("running server: {}", executable.display());
    let working_dir = executable.parent().ok_or_else(|| RunError::ServerMissingWorkingDir {
        path: executable.to_path_buf(),
    })?;
    let inspect = RunInspectConfig::resolve(inspect)?;
    let mut cmd = Command::new(executable);
    cmd.current_dir(working_dir);
    if let Some(inspect) = inspect {
        cmd.env(acacia_inspection::ENV_INSPECT_LISTEN, inspect.listen_addr.to_string())
            .env(acacia_inspection::ENV_INSPECT_TOKEN, inspect.token.to_hex());
    }
    let server = cmd.spawn().map_err(|source| RunError::ServerSpawn {
        path: executable.to_path_buf(),
        source,
    })?;
    wait_for_server(server, cancellation, SERVER_SHUTDOWN)
}

/// Wait until `server` ends. Once the run is cancelled, a server that does not
/// end within `shutdown` is killed.
fn wait_for_server(mut server: Child, cancellation: &AtomicBool, shutdown: Duration) -> Result<(), RunError> {
    loop {
        let ended = server.wait_timeout(CANCELLATION_POLL)?;
        if cancellation.load(Ordering::Acquire) {
            if ended.is_none() && server.wait_timeout(shutdown)?.is_none() {
                server.kill()?;
                server.wait()?;
            }
            return Err(RunError::Interrupted);
        }
        match ended {
            Some(status) if status.success() => return Ok(()),
            Some(status) => return Err(RunError::ServerNonZeroExit { status }),
            None => {}
        }
    }
}

/// Build the client of `target`, until the run is cancelled.
fn build_client(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    cancellation: &Arc<AtomicBool>,
) -> Result<BuildPaths, BuildError> {
    let options = BuildOptions {
        cancellation: Some(Arc::clone(cancellation)),
        ..Default::default()
    };
    cmd_build_with_options(project_dir, profile, target, RuntimeRole::Client, options)
}

/// A game process that does not outlive the run: dropping it ends it and its
/// descendants.
struct RunningProcess {
    child: Child,
    containment: ProcessContainment,
}

impl RunningProcess {
    /// Start `command`, whose pipelines are cached where this process's are.
    fn spawn(command: &mut Command) -> Result<Self, ProcessSpawnError> {
        acacia_paths::pipeline_cache::share_directory(command);
        let (child, containment) = ProcessContainment::spawn_bound_to_parent(command)?;
        Ok(Self { child, containment })
    }

    /// The status of the process once it ended, and its descendants with it.
    fn exit_status(&mut self) -> io::Result<Option<ExitStatus>> {
        if !child_has_exited(&mut self.child)? {
            return Ok(None);
        }
        // Until the process is reaped, its id names no group but its own.
        self.containment.terminate()?;
        self.child.wait().map(Some)
    }
}

impl Drop for RunningProcess {
    fn drop(&mut self) {
        let _ = self.containment.terminate();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn check_cancellation(cancellation: &AtomicBool) -> Result<(), RunError> {
    if cancellation.load(Ordering::Acquire) {
        return Err(RunError::Interrupted);
    }
    Ok(())
}

/// Leave a launched app running for `duration`, or fail once the run is
/// cancelled.
fn keep_running(duration: Duration, cancellation: &AtomicBool) -> Result<(), RunError> {
    let deadline = Instant::now() + duration;
    loop {
        check_cancellation(cancellation)?;
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(CANCELLATION_POLL));
    }
}

fn server_target_runs_on_host(target: TargetPlatform) -> bool {
    target.supports_server_build() && target.is_native_host()
}

fn smoke_duration(smoke_seconds: Option<u64>) -> Result<Option<Duration>, RunError> {
    smoke_seconds
        .map(|seconds| {
            if seconds == 0 {
                Err(RunError::ZeroSmokeDuration)
            } else {
                Ok(Duration::from_secs(seconds))
            }
        })
        .transpose()
}

#[cfg(test)]
#[path = "tests/run/mod.rs"]
mod tests;
