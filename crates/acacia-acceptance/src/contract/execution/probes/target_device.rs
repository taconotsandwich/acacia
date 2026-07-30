use std::{ffi::OsString, path::PathBuf};

use super::{
    ConcreteProbeResult, ExecutionTarget, TargetDeviceOwner, ANDROID_TARGET_DEVICE_PROBE_ID,
    IOS_TARGET_DEVICE_PROBE_ID, WINDOWS_TARGET_DEVICE_PROBE_ID,
};
use crate::{PlatformTarget, TARGET_DEVICE_ID_ENV, TARGET_DEVICE_RUNNER_PATH_ENV};

pub(super) fn target_device_probe(
    execution_target: ExecutionTarget,
) -> Result<(&'static str, ConcreteProbeResult<TargetDeviceOwner>), String> {
    target_device_probe_with(execution_target, std::env::var_os)
}

pub(super) fn target_device_probe_with(
    execution_target: ExecutionTarget,
    mut environment: impl FnMut(&'static str) -> Option<OsString>,
) -> Result<(&'static str, ConcreteProbeResult<TargetDeviceOwner>), String> {
    let (target, probe_id, target_name) = target_identity(execution_target)?;
    let runner = environment(TARGET_DEVICE_RUNNER_PATH_ENV);
    let device_id = environment(TARGET_DEVICE_ID_ENV);
    let (runner, device_id) = match (runner, device_id) {
        (None, None) => {
            return Ok((
                probe_id,
                ConcreteProbeResult::Unavailable {
                    reason: format!(
                        "{target_name} actual-target runner is unavailable; \
                         {TARGET_DEVICE_RUNNER_PATH_ENV} and {TARGET_DEVICE_ID_ENV} are not \
                         configured, and cross-compiling or inspecting a package cannot mark \
                         runtime execution passed"
                    ),
                },
            ));
        }
        (Some(_), None) => {
            return Ok((
                probe_id,
                ConcreteProbeResult::Failed {
                    reason: format!(
                        "{target_name} target-device configuration provides \
                         {TARGET_DEVICE_RUNNER_PATH_ENV} without {TARGET_DEVICE_ID_ENV}"
                    ),
                },
            ));
        }
        (None, Some(_)) => {
            return Ok((
                probe_id,
                ConcreteProbeResult::Failed {
                    reason: format!(
                        "{target_name} target-device configuration provides \
                         {TARGET_DEVICE_ID_ENV} without {TARGET_DEVICE_RUNNER_PATH_ENV}"
                    ),
                },
            ));
        }
        (Some(runner), Some(device_id)) => (runner, device_id),
    };
    let device_id = match device_id.into_string() {
        Ok(device_id) if !device_id.trim().is_empty() && device_id.trim() == device_id => device_id,
        Ok(_) => {
            return Ok((
                probe_id,
                ConcreteProbeResult::Failed {
                    reason: format!(
                        "{target_name} {TARGET_DEVICE_ID_ENV} must be nonempty and have no \
                         surrounding whitespace"
                    ),
                },
            ));
        }
        Err(_) => {
            return Ok((
                probe_id,
                ConcreteProbeResult::Failed {
                    reason: format!("{target_name} {TARGET_DEVICE_ID_ENV} must be valid UTF-8"),
                },
            ));
        }
    };
    let owner = match TargetDeviceOwner::capture(target, PathBuf::from(runner), device_id) {
        Ok(owner) => owner,
        Err(reason) => {
            return Ok((
                probe_id,
                ConcreteProbeResult::Failed {
                    reason: format!("{target_name} target-device configuration failed: {reason}"),
                },
            ));
        }
    };
    let facts = owner.facts();
    Ok((probe_id, ConcreteProbeResult::Available { facts, owner }))
}

fn target_identity(
    execution_target: ExecutionTarget,
) -> Result<(PlatformTarget, &'static str, &'static str), String> {
    match execution_target.platform_target() {
        Some(PlatformTarget::Windows) => Ok((
            PlatformTarget::Windows,
            WINDOWS_TARGET_DEVICE_PROBE_ID,
            "Windows",
        )),
        Some(PlatformTarget::Ios) => Ok((PlatformTarget::Ios, IOS_TARGET_DEVICE_PROBE_ID, "iOS")),
        Some(PlatformTarget::Android) => Ok((
            PlatformTarget::Android,
            ANDROID_TARGET_DEVICE_PROBE_ID,
            "Android",
        )),
        Some(PlatformTarget::AndroidArm64) => Err(
            "android-arm64 selects Android build staging, not Android runtime execution".to_owned(),
        ),
        Some(PlatformTarget::WebWasm32) => {
            Err("web export is not target-device runtime execution".to_owned())
        }
        None => Err(
            "target-device launch requires an exact Windows, iOS, or Android execution target"
                .to_owned(),
        ),
    }
}

#[cfg(test)]
mod tests {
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
        let target =
            ExecutionTarget::for_platform(AutomationMode::Automated, PlatformTarget::Windows);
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
        let target =
            ExecutionTarget::for_platform(AutomationMode::Automated, PlatformTarget::Android);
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
}
