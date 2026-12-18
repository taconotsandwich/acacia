//! `acacia run` -- build a project for a target, deploy it to a connected
//! device/emulator or browser, and launch it.
//!
//! Android assembles the debug APK from the Gradle project that `acacia build
//! --target android` emits, installs it over `adb`, and starts the
//! `NativeActivity`. iOS Simulator builds the generated Xcode project, installs
//! the `.app` with `simctl`, and launches it. Web serves the generated browser
//! bundle on localhost. Desktop targets launch the packaged application.

use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use acacia_asset::RuntimeRole;
use acacia_build::{BuildContext, BuildProfile, TargetPlatform};
use acacia_build::{BuildOptions, EnvOverrides, cmd_build_with_options};
use acacia_inspection::{ENV_INSPECT_TOKEN, InspectToken, parse_inspect_arg};

use crate::error::RunError;

mod android;
mod desktop;
mod ios;
mod web;
mod web_relay;

use android::run_android;
use ios::run_ios_simulator;
#[cfg(test)]
use ios::{SimctlDevice, parse_simctl_devices};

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
    smoke_seconds: Option<u64>,
    web_port: Option<u16>,
    open_browser: bool,
    inspect: Option<&str>,
) -> Result<(), RunError> {
    let smoke = smoke_duration(smoke_seconds)?;
    let inspect = RunInspectConfig::resolve(inspect)?;
    if target != TargetPlatform::Web && (web_port.is_some() || !open_browser) {
        return Err(RunError::WebOnlyFlags);
    }
    match target {
        TargetPlatform::Android => run_android(project_dir, profile, smoke, inspect.as_ref()),
        TargetPlatform::IosSimulator => run_ios_simulator(project_dir, profile, smoke, inspect.as_ref()),
        TargetPlatform::Web => web::run_web(project_dir, profile, smoke, web_port, open_browser, inspect),
        target if target.supports_server_build() => {
            desktop::run_desktop(project_dir, profile, target, smoke, inspect.as_ref())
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
) -> Result<(), RunError> {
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
        ..Default::default()
    };
    cmd_build_with_options(project_dir, profile, target, RuntimeRole::Server, options).map_err(RunError::from)?;
    let ctx = BuildContext::new(project_dir, profile, target, RuntimeRole::Server, None)?;
    let executable = ctx
        .linked_executable_path()
        .ok_or(RunError::ServerExecutableUnavailable { target })?;
    run_server_executable(&executable, inspect)
}

fn run_server_executable(executable: &Path, inspect: Option<&str>) -> Result<(), RunError> {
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
    let status = cmd.status().map_err(|source| RunError::ServerSpawn {
        path: executable.to_path_buf(),
        source,
    })?;
    if !status.success() {
        return Err(RunError::ServerNonZeroExit { status });
    }
    Ok(())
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
