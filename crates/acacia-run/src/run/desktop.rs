use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use acacia_build::{BuildContext, BuildProfile, ImportRole, TargetPlatform, cmd_build};
use acacia_process_supervisor::ProcessContainment;
use wait_timeout::ChildExt;

use crate::error::RunError;
use crate::run::RunInspectConfig;

pub(super) fn run_desktop(
    project: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    smoke: Option<Duration>,
    inspect: Option<&RunInspectConfig>,
) -> Result<(), RunError> {
    if !target.is_native_host() {
        return Err(RunError::Other(format!(
            "cannot run target '{}' on this {} {} host; use acacia build --target {} to cross-build",
            target.package_token(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            target.package_token()
        )));
    }
    cmd_build(project, profile, target, ImportRole::Client)?;
    let context = BuildContext::new(project, profile, target)?;
    let executable = packaged_executable(&context);
    let canceled = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&canceled);
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))
        .map_err(|error| RunError::Other(format!("cannot install run interrupt handler: {error}")))?;
    run_executable(&executable, smoke, inspect, &|| canceled.load(Ordering::Relaxed))
}

fn packaged_executable(context: &BuildContext) -> PathBuf {
    let bundle = context.build_dir.join("bundle");
    let product = context.product_name();
    match context.target {
        TargetPlatform::MacOS => bundle.join(format!("{product}.app/Contents/MacOS/{product}")),
        TargetPlatform::Windows => bundle.join(&product).join(format!("{product}.exe")),
        _ => bundle.join(&product).join(&product),
    }
}

struct RunningPlayer {
    child: Child,
    containment: ProcessContainment,
}

impl Drop for RunningPlayer {
    fn drop(&mut self) {
        let _ = self.containment.terminate();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn run_executable(
    executable: &Path,
    smoke: Option<Duration>,
    inspect: Option<&RunInspectConfig>,
    canceled: &dyn Fn() -> bool,
) -> Result<(), RunError> {
    if !executable.is_file() {
        return Err(RunError::Other(format!(
            "packaged player not found: {}",
            executable.display()
        )));
    }
    let directory = executable
        .parent()
        .ok_or_else(|| RunError::Other("player has no working directory".into()))?;
    let mut command = Command::new(executable);
    command.current_dir(directory);
    if let Some(inspect) = inspect {
        command
            .env(acacia_inspection::ENV_INSPECT_LISTEN, inspect.listen_addr.to_string())
            .env(acacia_inspection::ENV_INSPECT_TOKEN, inspect.token.to_hex());
    }
    eprintln!("running player: {}", executable.display());
    let (child, containment) =
        ProcessContainment::spawn(&mut command).map_err(|error| RunError::Other(error.to_string()))?;
    let mut player = RunningPlayer { child, containment };
    let deadline = smoke.map(|duration| Instant::now() + duration);
    loop {
        if canceled() {
            return Err(RunError::Other("player run interrupted".into()));
        }
        if let Some(status) = player.child.try_wait()? {
            return if smoke.is_some() {
                Err(RunError::Other(format!(
                    "player exited before the smoke duration elapsed: {status}"
                )))
            } else if status.success() {
                Ok(())
            } else {
                Err(RunError::Other(format!("player exited with status {status}")))
            };
        }
        let wait = deadline.map_or(Duration::from_millis(100), |deadline| {
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(100))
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
