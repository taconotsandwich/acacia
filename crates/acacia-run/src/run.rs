//! `acacia run` -- build a project for a target, deploy it to a connected
//! device/emulator or browser, and launch it.
//!
//! Android assembles the debug APK from the Gradle project that `acacia build
//! --target android` emits, installs it over `adb`, and starts the
//! `NativeActivity`. iOS Simulator builds the generated Xcode project, installs
//! the `.app` with `simctl`, and launches it. Web serves the generated browser
//! bundle on localhost. Other targets return a clear unsupported-target error.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use acacia_build::cmd_build;
use acacia_build::{BuildContext, BuildProfile, ImportRole, TargetPlatform};

use crate::error::RunError as CliError;

mod android;
mod ios;
mod web;

use android::run_android;
use ios::run_ios_simulator;
#[cfg(test)]
use ios::{parse_simctl_devices, SimctlDevice};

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
        other => Err(CliError::Other(format!(
            "`acacia run` does not support target `{}` yet (Android, iOS Simulator, and Web only)",
            other.as_str()
        ))),
    }
}

pub fn cmd_run_server(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
) -> Result<(), CliError> {
    if !target.supports_server_build() {
        return Err(CliError::Other(format!(
            "target '{}' does not support dedicated servers",
            target.package_token()
        )));
    }
    if !server_target_runs_on_host(target) {
        let target_arch = target.architecture();
        return Err(CliError::Other(format!(
            "cannot run server target '{}' ({target_arch}) on this {} host; use `acacia build --server --target {}` for cross-platform builds",
            target.package_token(),
            std::env::consts::ARCH,
            target.package_token()
        )));
    }

    cmd_build(project_dir, profile, target, ImportRole::Server).map_err(CliError::from)?;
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

/// Minimal `which`: is `name` resolvable on `PATH`?
fn which(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).find_map(|dir| {
        let candidate = dir.join(name);
        candidate.is_file().then_some(candidate)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_duration_rejects_zero_seconds() {
        assert_eq!(smoke_duration(None).unwrap(), None);
        assert_eq!(
            smoke_duration(Some(3)).unwrap(),
            Some(Duration::from_secs(3))
        );
        assert!(smoke_duration(Some(0)).is_err());
    }

    #[test]
    fn server_run_accepts_only_host_compatible_desktop_targets() {
        let host = TargetPlatform::detect_host();
        assert_eq!(server_target_runs_on_host(host), host.is_native_host());
        assert!(!server_target_runs_on_host(TargetPlatform::Android));
        assert!(!server_target_runs_on_host(TargetPlatform::Ios));
        assert!(!server_target_runs_on_host(TargetPlatform::Web));
    }

    #[test]
    fn simctl_device_parser_reads_booted_and_shutdown_devices() {
        let devices = parse_simctl_devices(
            r#"
== Devices ==
-- iOS 19.0 --
    iPhone 16 Pro (11111111-2222-3333-4444-555555555555) (Booted)
    iPad Air 13-inch (66666666-7777-8888-9999-AAAAAAAAAAAA) (Shutdown)
"#,
        );

        assert_eq!(
            devices,
            vec![
                SimctlDevice {
                    name: "iPhone 16 Pro".to_string(),
                    udid: "11111111-2222-3333-4444-555555555555".to_string(),
                    state: "Booted".to_string(),
                },
                SimctlDevice {
                    name: "iPad Air 13-inch".to_string(),
                    udid: "66666666-7777-8888-9999-AAAAAAAAAAAA".to_string(),
                    state: "Shutdown".to_string(),
                },
            ]
        );
    }
}
