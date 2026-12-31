use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

use acacia_asset::RuntimeRole;
use acacia_build::{BuildProfile, TargetPlatform};
use acacia_project::play_plan::InstanceTarget;
use wait_timeout::ChildExt;

use crate::error::RunError;
use crate::run::{CANCELLATION_POLL, RunFolder, RunInspectConfig, RunningProcess, build_client, check_cancellation};

pub(super) fn run_desktop(
    project: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    smoke: Option<Duration>,
    inspect: Option<&RunInspectConfig>,
    cancellation: &Arc<AtomicBool>,
) -> Result<(), RunError> {
    check_host(target)?;
    let folder = RunFolder::new(project);
    let bundle_dir = folder.bundle_dir(RuntimeRole::Client, InstanceTarget::Native)?;
    let executable = build_player(project, profile, target, Some(bundle_dir), cancellation)?;
    run_executable(&executable, smoke, inspect, cancellation)
}

/// Build the player of `target`, until the run is cancelled, with its bundle in
/// `bundle_dir` in place of the product's own, and find its executable. A
/// target this host cannot run fails before the build.
pub(super) fn build_player(
    project: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    bundle_dir: Option<PathBuf>,
    cancellation: &Arc<AtomicBool>,
) -> Result<PathBuf, RunError> {
    check_host(target)?;
    let paths = build_client(project, profile, target, bundle_dir, cancellation)?;
    paths.bundle_executable().ok_or(RunError::UnsupportedTarget { target })
}

/// Refuse a target that this host cannot run.
fn check_host(target: TargetPlatform) -> Result<(), RunError> {
    if target.is_native_host() {
        return Ok(());
    }
    Err(RunError::DesktopHostMismatch {
        target,
        host_os: std::env::consts::OS,
        host_arch: std::env::consts::ARCH,
    })
}

fn run_executable(
    executable: &Path,
    smoke: Option<Duration>,
    inspect: Option<&RunInspectConfig>,
    cancellation: &AtomicBool,
) -> Result<(), RunError> {
    if !executable.is_file() {
        return Err(RunError::PlayerNotFound {
            path: executable.to_path_buf(),
        });
    }
    let directory = executable.parent().ok_or(RunError::PlayerMissingWorkingDir)?;
    let mut command = Command::new(executable);
    command.current_dir(directory);
    if let Some(inspect) = inspect {
        command
            .env(acacia_inspection::ENV_INSPECT_LISTEN, inspect.listen_addr.to_string())
            .env(acacia_inspection::ENV_INSPECT_TOKEN, inspect.token.to_hex());
    }
    eprintln!("running player: {}", executable.display());
    let mut player = RunningProcess::spawn(&mut command)?;
    let deadline = smoke.map(|duration| Instant::now() + duration);
    loop {
        check_cancellation(cancellation)?;
        if let Some(status) = player.child.try_wait()? {
            return if smoke.is_some() {
                Err(RunError::PlayerSmokeExitedEarly { status })
            } else if status.success() {
                Ok(())
            } else {
                Err(RunError::PlayerNonZeroExit { status })
            };
        }
        let wait = deadline.map_or(CANCELLATION_POLL, |deadline| {
            deadline
                .saturating_duration_since(Instant::now())
                .min(CANCELLATION_POLL)
        });
        if wait.is_zero() {
            return Ok(());
        }
        player.child.wait_timeout(wait)?;
    }
}

#[cfg(test)]
#[path = "../tests/desktop.rs"]
mod tests;
