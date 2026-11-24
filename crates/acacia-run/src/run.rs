//! `acacia run` -- build a project for a target, deploy it to a connected
//! device/emulator or browser, and launch it.
//!
//! Android assembles the debug APK from the Gradle project that `acacia build
//! --target android` emits, installs it over `adb`, and starts the
//! `NativeActivity`. iOS Simulator builds the generated Xcode project, installs
//! the `.app` with `simctl`, and launches it. Web serves the generated browser
//! bundle on localhost. Desktop targets launch the packaged application.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use acacia_build::{BuildContext, BuildProfile, ImportRole, TargetPlatform};
use acacia_build::{BuildOptions, EnvOverrides, cmd_build_with_options};

use crate::error::RunError as CliError;

mod android;
mod desktop;
mod ios;
mod web;

use android::run_android;
use ios::run_ios_simulator;
#[cfg(test)]
use ios::{SimctlDevice, parse_simctl_devices};

pub fn cmd_run(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    smoke_seconds: Option<u64>,
    web_port: Option<u16>,
    open_browser: bool,
) -> Result<(), CliError> {
    let smoke = smoke_duration(smoke_seconds)?;
    if target != TargetPlatform::Web && (web_port.is_some() || !open_browser) {
        return Err(CliError::Other(
            "--web-port and --no-open are only valid with --target web".to_string(),
        ));
    }
    match target {
        TargetPlatform::Android => run_android(project_dir, profile, smoke),
        TargetPlatform::IosSimulator => run_ios_simulator(project_dir, profile, smoke),
        TargetPlatform::Web => web::run_web(project_dir, profile, smoke, web_port, open_browser),
        target if target.supports_server_build() => {
            desktop::run_desktop(project_dir, profile, target, smoke)
        }
        other => Err(CliError::Other(format!(
            "`acacia run` does not support target `{}` (use a native desktop, Android, iOS Simulator, or Web target)",
            other.as_str()
        ))),
    }
}

pub fn cmd_run_server(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    overrides: EnvOverrides,
) -> Result<(), CliError> {
    if !target.supports_server_build() {
        return Err(CliError::Other(format!(
            "target '{}' does not support dedicated servers",
            target.package_token()
        )));
    }
    if !server_target_runs_on_host(target) {
        let target_arch = target
            .fixed_architecture()
            .expect("detected host platforms have a fixed architecture");
        return Err(CliError::Other(format!(
            "cannot run server target '{}' ({target_arch}) on this {} host; use `acacia build --server --target {}` for cross-platform builds",
            target.package_token(),
            std::env::consts::ARCH,
            target.package_token()
        )));
    }

    let options = BuildOptions {
        overrides,
        ..Default::default()
    };
    cmd_build_with_options(project_dir, profile, target, ImportRole::Server, options)
        .map_err(CliError::from)?;
    let ctx = BuildContext::new_server(project_dir, profile, target)?;
    let executable = ctx.linked_executable_path().ok_or_else(|| {
        CliError::Other(format!(
            "server executable is unavailable for target '{}'",
            target.package_token()
        ))
    })?;
    if !executable.is_file() {
        return Err(CliError::Other(format!(
            "server executable was not staged at {}",
            executable.display()
        )));
    }

    eprintln!("running server: {}", executable.display());
    let working_dir = executable.parent().ok_or_else(|| {
        CliError::Other(format!(
            "server executable has no working directory: {}",
            executable.display()
        ))
    })?;
    let status = Command::new(&executable)
        .current_dir(working_dir)
        .status()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to run server executable {}: {err}",
                executable.display()
            ))
        })?;
    if !status.success() {
        return Err(CliError::Other(format!(
            "server exited with status {status}"
        )));
    }
    Ok(())
}

fn server_target_runs_on_host(target: TargetPlatform) -> bool {
    target.supports_server_build() && target.is_native_host()
}

fn smoke_duration(smoke_seconds: Option<u64>) -> Result<Option<Duration>, CliError> {
    smoke_seconds
        .map(|seconds| {
            if seconds == 0 {
                Err(CliError::Other(
                    "--smoke-seconds must be at least 1".to_string(),
                ))
            } else {
                Ok(Duration::from_secs(seconds))
            }
        })
        .transpose()
}

#[cfg(test)]
#[path = "tests/run/mod.rs"]
mod tests;
