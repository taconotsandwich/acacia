use std::{
    fs,
    path::{Path, PathBuf},
};

use super::super::toolchain::test_support::TestProbeSystem;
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

fn execution_target(target: PlatformTarget) -> ExecutionTarget {
    ExecutionTarget::for_platform(AutomationMode::Automated, target)
}

#[test]
fn configured_target_device_retains_exact_runner_and_device() {
    assert_eq!(
        crate::executable_artifact::ExecutableRole::TargetDeviceRunner.environment_variable(),
        TARGET_DEVICE_RUNNER_PATH_ENV
    );
    let runner = RunnerFixture::new();
    let mut system = TestProbeSystem::new("target-device-windows");
    system.set_var(TARGET_DEVICE_RUNNER_PATH_ENV, runner.path.clone());
    system.set_var(WINDOWS_DEVICE_ID_ENV, "windows-device-17");
    let (probe_id, result) =
        target_device_probe_with(execution_target(PlatformTarget::Windows), &system).unwrap();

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
    assert_eq!(owner.adb_directory(), None);
    owner.validate_unchanged().unwrap();
    assert!(runner.directory.path().is_dir());
}

#[test]
fn partial_target_device_configuration_is_failed_not_unavailable() {
    let mut system = TestProbeSystem::new("target-device-partial");
    system.set_var(ANDROID_DEVICE_ID_ENV, "android-device");
    let (_, result) =
        target_device_probe_with(execution_target(PlatformTarget::Android), &system).unwrap();

    let ConcreteProbeResult::Failed { reason } = result else {
        panic!("partial target-device configuration must fail")
    };
    assert!(reason.contains(TARGET_DEVICE_RUNNER_PATH_ENV));
    assert!(reason.contains(ANDROID_DEVICE_ID_ENV));
}

#[test]
fn android_target_device_retains_the_sdk_platform_tools_adb() {
    let runner = RunnerFixture::new();
    let mut system = TestProbeSystem::new("target-device-android");
    let sdk = system.root().join("sdk");
    system.add_file(sdk.join("platform-tools/adb"));
    system.set_var("ANDROID_HOME", sdk.clone());
    system.set_var(TARGET_DEVICE_RUNNER_PATH_ENV, runner.path.clone());
    system.set_var(ANDROID_DEVICE_ID_ENV, "emulator-5554");
    let (probe_id, result) =
        target_device_probe_with(execution_target(PlatformTarget::Android), &system).unwrap();

    assert_eq!(probe_id, ANDROID_TARGET_DEVICE_PROBE_ID);
    let ConcreteProbeResult::Available { facts, owner } = result else {
        panic!("Android target-device configuration with the SDK adb must be available")
    };
    assert_eq!(
        facts,
        CapabilityProbeFacts::TargetDevice {
            target: PlatformTarget::Android,
            runner: runner.path.to_str().unwrap().to_owned(),
            device_id: "emulator-5554".to_owned(),
        }
    );
    assert_eq!(
        owner.adb_directory(),
        Some(sdk.join("platform-tools").as_path())
    );
}

#[test]
fn configured_android_device_without_sdk_adb_fails() {
    let runner = RunnerFixture::new();
    let mut system = TestProbeSystem::new("target-device-android-without-adb");
    let sdk = system.root().join("sdk");
    system.add_dir(sdk.clone());
    system.set_var("ANDROID_HOME", sdk);
    system.set_var(TARGET_DEVICE_RUNNER_PATH_ENV, runner.path.clone());
    system.set_var(ANDROID_DEVICE_ID_ENV, "emulator-5554");
    let (_, result) =
        target_device_probe_with(execution_target(PlatformTarget::Android), &system).unwrap();

    let ConcreteProbeResult::Failed { reason } = result else {
        panic!("a configured Android device without the SDK adb must fail")
    };
    assert!(reason.contains("platform-tools"), "{reason}");
}

#[test]
fn ios_target_device_reads_only_its_own_device_variable() {
    let mut system = TestProbeSystem::new("target-device-ios");
    system.set_var(ANDROID_DEVICE_ID_ENV, "emulator-5554");
    system.set_var(WINDOWS_DEVICE_ID_ENV, "windows-device-17");
    let (probe_id, result) =
        target_device_probe_with(execution_target(PlatformTarget::Ios), &system).unwrap();

    assert_eq!(probe_id, IOS_TARGET_DEVICE_PROBE_ID);
    let ConcreteProbeResult::Unavailable { reason } = result else {
        panic!("iOS target device must stay unavailable without its own variables")
    };
    assert!(reason.contains(IOS_DEVICE_ID_ENV), "{reason}");
    assert!(!reason.contains(ANDROID_DEVICE_ID_ENV), "{reason}");
    assert!(!reason.contains(WINDOWS_DEVICE_ID_ENV), "{reason}");

    let runner = RunnerFixture::new();
    system.set_var(TARGET_DEVICE_RUNNER_PATH_ENV, runner.path.clone());
    system.set_var(IOS_DEVICE_ID_ENV, "ios-simulator-udid");
    let (_, result) =
        target_device_probe_with(execution_target(PlatformTarget::Ios), &system).unwrap();
    let ConcreteProbeResult::Available { owner, .. } = result else {
        panic!("complete iOS target-device configuration must be available")
    };
    assert_eq!(owner.device_id(), "ios-simulator-udid");
    assert_eq!(owner.adb_directory(), None);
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
