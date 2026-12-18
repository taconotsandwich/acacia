use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use acacia_asset::RuntimeRole;
use acacia_build::bundle::sanitize_identifier;
use acacia_build::cmd_build;
use acacia_build::{BuildProfile, TargetPlatform};
use acacia_project::manifest::ProjectManifest;

use crate::error::RunError;
use crate::run::RunInspectConfig;

pub(super) fn run_ios_simulator(
    project_dir: &Path,
    profile: BuildProfile,
    smoke: Option<Duration>,
    inspect: Option<&RunInspectConfig>,
) -> Result<(), RunError> {
    if !cfg!(target_os = "macos") {
        return Err(RunError::IosSimulatorRequiresMacOs {
            host_os: std::env::consts::OS,
        });
    }

    cmd_build(project_dir, profile, TargetPlatform::IosSimulator, RuntimeRole::Client).map_err(RunError::from)?;

    let manifest = ProjectManifest::load(project_dir)?;
    let app_name = manifest.project.name.clone();
    let bundle_id = format!("com.acacia.{}", sanitize_identifier(&app_name));
    let ios_project = project_dir
        .join("builds")
        .join(TargetPlatform::IosSimulator.as_str())
        .join(profile.cargo_profile())
        .join("bundle")
        .join(format!("{app_name}-ios"));
    if !ios_project
        .join(format!("{app_name}.xcodeproj/project.pbxproj"))
        .exists()
    {
        return Err(RunError::IosXcodeProjectNotFound { path: ios_project });
    }

    let app = build_ios_simulator_app(&ios_project, &app_name)?;
    let xcrun = resolve_xcrun()?;
    let simulator = select_ios_simulator(&xcrun)?;
    boot_ios_simulator(&xcrun, &simulator)?;
    simctl_install(&xcrun, &simulator.udid, &app)?;
    simctl_launch(&xcrun, &simulator.udid, &bundle_id, inspect)?;
    eprintln!("launched {bundle_id} on {} ({})", simulator.name, simulator.udid);

    if let Some(duration) = smoke {
        ios_simulator_smoke(&xcrun, &simulator.udid, &bundle_id, &app_name, duration)?;
    }

    Ok(())
}

pub(super) fn build_ios_simulator_app(ios_project: &Path, app_name: &str) -> Result<PathBuf, RunError> {
    let xcodebuild = resolve_xcodebuild()?;
    build_ios_simulator_app_with(&xcodebuild, ios_project, app_name)
}

pub(super) fn build_ios_simulator_app_with(
    xcodebuild: &Path,
    ios_project: &Path,
    app_name: &str,
) -> Result<PathBuf, RunError> {
    let ios_project = ios_project
        .canonicalize()
        .map_err(|source| RunError::IosProjectResolve {
            path: ios_project.to_path_buf(),
            source,
        })?;
    let build_dir = ios_project.join("build/Debug-iphonesimulator");
    std::fs::create_dir_all(&build_dir).map_err(|source| RunError::IosBuildDirCreate {
        path: build_dir.clone(),
        source,
    })?;
    let xcodeproj = ios_project.join(format!("{app_name}.xcodeproj"));
    eprintln!("building iOS Simulator app with {}...", xcodebuild.display());
    let status = Command::new(xcodebuild)
        .arg("-project")
        .arg(&xcodeproj)
        .arg("-target")
        .arg(app_name)
        .arg("-configuration")
        .arg("Debug")
        .arg("-sdk")
        .arg("iphonesimulator")
        .arg("CODE_SIGNING_ALLOWED=NO")
        .arg("ARCHS=arm64")
        .arg("ONLY_ACTIVE_ARCH=YES")
        .arg(format!("CONFIGURATION_BUILD_DIR={}", build_dir.display()))
        .arg("build")
        .status()
        .map_err(|source| RunError::XcodebuildSpawn {
            path: xcodebuild.to_path_buf(),
            source,
        })?;
    if !status.success() {
        return Err(RunError::XcodebuildNonZeroExit { status });
    }

    let app = build_dir.join(format!("{app_name}.app"));
    if app.join("Info.plist").exists() {
        Ok(app)
    } else {
        Err(RunError::IosAppBundleNotFound { path: app })
    }
}

fn resolve_xcodebuild() -> Result<PathBuf, RunError> {
    acacia_fs::find_executable("xcodebuild").ok_or(RunError::XcodebuildNotFound)
}

fn resolve_xcrun() -> Result<PathBuf, RunError> {
    acacia_fs::find_executable("xcrun").ok_or(RunError::XcrunNotFound)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SimctlDevice {
    pub(super) name: String,
    pub(super) udid: String,
    pub(super) state: String,
}

fn select_ios_simulator(xcrun: &Path) -> Result<SimctlDevice, RunError> {
    if let Some(udid) = std::env::var("ACACIA_IOS_SIMULATOR_UDID")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        return Ok(SimctlDevice {
            name: "ACACIA_IOS_SIMULATOR_UDID".to_string(),
            udid,
            state: "Unknown".to_string(),
        });
    }

    let booted = simctl_list_devices(xcrun, &["devices", "booted"])?;
    if let Some(device) = parse_simctl_devices(&booted).into_iter().next() {
        return Ok(device);
    }

    let available = simctl_list_devices(xcrun, &["devices", "available"])?;
    let devices = parse_simctl_devices(&available);
    devices
        .iter()
        .find(|device| device.name.contains("iPhone"))
        .cloned()
        .or_else(|| devices.into_iter().next())
        .ok_or(RunError::NoIosSimulatorAvailable)
}

pub(super) fn simctl_list_devices(xcrun: &Path, args: &[&str]) -> Result<String, RunError> {
    let output = Command::new(xcrun)
        .arg("simctl")
        .arg("list")
        .args(args)
        .output()
        .map_err(|source| RunError::XcrunSpawn {
            command: "`xcrun simctl list`",
            source,
        })?;
    if !output.status.success() {
        return Err(RunError::XcrunNonZeroExit {
            command: format!("`xcrun simctl list {}`", args.join(" ")),
            status: output.status,
            stderr: Some(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

pub(super) fn parse_simctl_devices(output: &str) -> Vec<SimctlDevice> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let state_start = line.rfind(" (")?;
            let state = line.get(state_start + 2..line.len().checked_sub(1)?)?.to_string();
            let prefix = line.get(..state_start)?;
            let udid_start = prefix.rfind(" (")?;
            let name = prefix.get(..udid_start)?.trim().to_string();
            let udid = prefix.get(udid_start + 2..prefix.len().checked_sub(1)?)?.to_string();
            (!name.is_empty() && !udid.is_empty()).then_some(SimctlDevice { name, udid, state })
        })
        .collect()
}

fn boot_ios_simulator(xcrun: &Path, simulator: &SimctlDevice) -> Result<(), RunError> {
    if simulator.state != "Booted" {
        let output = Command::new(xcrun)
            .arg("simctl")
            .arg("boot")
            .arg(&simulator.udid)
            .output()
            .map_err(|source| RunError::XcrunSpawn {
                command: "`xcrun simctl boot`",
                source,
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !stderr.contains("Unable to boot device in current state: Booted") {
                return Err(RunError::XcrunNonZeroExit {
                    command: format!("`xcrun simctl boot {}`", simulator.udid),
                    status: output.status,
                    stderr: Some(stderr.trim().to_string()),
                });
            }
        }
    }

    let status = Command::new(xcrun)
        .arg("simctl")
        .arg("bootstatus")
        .arg(&simulator.udid)
        .arg("-b")
        .status()
        .map_err(|source| RunError::XcrunSpawn {
            command: "`xcrun simctl bootstatus`",
            source,
        })?;
    if !status.success() {
        return Err(RunError::XcrunNonZeroExit {
            command: format!("`xcrun simctl bootstatus {}`", simulator.udid),
            status,
            stderr: None,
        });
    }
    Ok(())
}

pub(super) fn simctl_install(xcrun: &Path, udid: &str, app: &Path) -> Result<(), RunError> {
    eprintln!("installing {} into simulator {udid}...", app.display());
    let status = Command::new(xcrun)
        .arg("simctl")
        .arg("install")
        .arg(udid)
        .arg(app)
        .status()
        .map_err(|source| RunError::XcrunSpawn {
            command: "`xcrun simctl install`",
            source,
        })?;
    if !status.success() {
        return Err(RunError::XcrunNonZeroExit {
            command: format!("`xcrun simctl install {udid} {}`", app.display()),
            status,
            stderr: None,
        });
    }
    Ok(())
}

pub(super) fn simctl_launch(
    xcrun: &Path,
    udid: &str,
    bundle_id: &str,
    inspect: Option<&RunInspectConfig>,
) -> Result<(), RunError> {
    let mut cmd = Command::new(xcrun);
    cmd.arg("simctl").arg("launch").arg(udid).arg(bundle_id);
    if let Some(inspect) = inspect {
        cmd.env(
            format!("SIMCTL_CHILD_{}", acacia_inspection::ENV_INSPECT_LISTEN),
            inspect.listen_addr.to_string(),
        )
        .env(
            format!("SIMCTL_CHILD_{}", acacia_inspection::ENV_INSPECT_TOKEN),
            inspect.token.to_hex(),
        );
    }
    let output = cmd.output().map_err(|source| RunError::XcrunSpawn {
        command: "`xcrun simctl launch`",
        source,
    })?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(RunError::XcrunNonZeroExit {
            command: format!("`xcrun simctl launch {udid} {bundle_id}`"),
            status: output.status,
            stderr: Some(detail.trim().to_string()),
        });
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !stdout.trim().is_empty() {
        eprintln!("{}", stdout.trim());
    }
    Ok(())
}

fn ios_simulator_smoke(
    xcrun: &Path,
    udid: &str,
    bundle_id: &str,
    app_name: &str,
    duration: Duration,
) -> Result<(), RunError> {
    eprintln!(
        "smoke: waiting {}s for iOS Simulator app survival...",
        duration.as_secs()
    );
    std::thread::sleep(duration);

    let terminate = Command::new(xcrun)
        .arg("simctl")
        .arg("terminate")
        .arg(udid)
        .arg(bundle_id)
        .output()
        .map_err(|source| RunError::XcrunSpawn {
            command: "`xcrun simctl terminate`",
            source,
        })?;
    let logs = simctl_log_show(xcrun, udid, app_name).unwrap_or_else(|err| format!("simctl logs unavailable: {err}"));
    eprintln!("iOS Simulator log tail:\n{logs}");

    if terminate.status.success() {
        eprintln!("smoke: iOS Simulator app stayed alive for {}s", duration.as_secs());
        Ok(())
    } else {
        Err(RunError::IosSmokeNotRunning {
            bundle_id: bundle_id.to_string(),
            seconds: duration.as_secs(),
            stderr: String::from_utf8_lossy(&terminate.stderr).trim().to_string(),
        })
    }
}

pub(super) fn simctl_log_show(xcrun: &Path, udid: &str, app_name: &str) -> Result<String, RunError> {
    let output = Command::new(xcrun)
        .arg("simctl")
        .arg("spawn")
        .arg(udid)
        .arg("log")
        .arg("show")
        .arg("--last")
        .arg("1m")
        .arg("--style")
        .arg("compact")
        .arg("--predicate")
        .arg(format!("process == \"{app_name}\""))
        .output()
        .map_err(|source| RunError::XcrunSpawn {
            command: "simulator log show",
            source,
        })?;
    if !output.status.success() {
        return Err(RunError::XcrunNonZeroExit {
            command: "simulator log show".to_string(),
            status: output.status,
            stderr: Some(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}
