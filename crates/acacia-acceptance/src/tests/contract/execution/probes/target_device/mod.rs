
use std::{
    fs,
    path::{Path, PathBuf},
};

use super::*;
use crate::{AutomationMode, CapabilityProbeFacts};

struct RunnerFixture {
    directory: tempfile::TempDir,
    path: PathBuf,
}

impl RunnerFixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory
            .path()
            .join(crate::executable_artifact::ExecutableRole::TargetDeviceRunner.file_name());
        fs::write(&path, b"reviewed target runner").unwrap();
        make_executable(&path);
        let path = path.canonicalize().unwrap();
        Self { directory, path }
    }
}

#[test]
fn configured_target_device_retains_exact_runner_and_device() {
    assert_eq!(
        crate::executable_artifact::ExecutableRole::TargetDeviceRunner.environment_variable(),
        TARGET_DEVICE_RUNNER_PATH_ENV
    );
    let runner = RunnerFixture::new();
    let target = ExecutionTarget::for_platform(AutomationMode::Automated, PlatformTarget::Windows);
    let (probe_id, result) = target_device_probe_with(target, |name| match name {
        TARGET_DEVICE_RUNNER_PATH_ENV => Some(runner.path.clone().into_os_string()),
        TARGET_DEVICE_ID_ENV => Some(OsString::from("windows-device-17")),
        _ => None,
    })
    .unwrap();

    assert_eq!(probe_id, WINDOWS_TARGET_DEVICE_PROBE_ID);
    let ConcreteProbeResult::Available { facts, owner } = result else {
        panic!("complete target-device configuration must be available")
    };
    assert_eq!(
        facts,
        CapabilityProbeFacts::TargetDevice {
            target: PlatformTarget::Windows,
            runner: runner.path.to_str().unwrap().to_owned(),
            device_id: "windows-device-17".to_owned(),
        }
    );
    assert_eq!(owner.runner_path(), runner.path);
    assert_eq!(owner.device_id(), "windows-device-17");
    owner.validate_unchanged().unwrap();
    assert!(runner.directory.path().is_dir());
}

#[test]
fn partial_target_device_configuration_is_failed_not_unavailable() {
    let target = ExecutionTarget::for_platform(AutomationMode::Automated, PlatformTarget::Android);
    let (_, result) = target_device_probe_with(target, |name| {
        (name == TARGET_DEVICE_ID_ENV).then(|| OsString::from("android-device"))
    })
    .unwrap();

    let ConcreteProbeResult::Failed { reason } = result else {
        panic!("partial target-device configuration must fail")
    };
    assert!(reason.contains(TARGET_DEVICE_RUNNER_PATH_ENV));
    assert!(reason.contains(TARGET_DEVICE_ID_ENV));
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;

    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(path, permissions).unwrap();
}

#[cfg(not(unix))]
fn make_executable(_: &Path) {}
