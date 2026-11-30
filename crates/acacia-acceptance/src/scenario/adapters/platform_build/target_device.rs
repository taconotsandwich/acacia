use std::{ffi::OsStr, path::Path, path::PathBuf, process::Command};

use acacia_asset::Sha256Digest;

use super::environment::set_controlled_command_path;
use crate::{CapabilityProbeLease, PlatformTarget, ScenarioCapability};

/// The device the runner child targets. The process-level device variables are
/// per target; the runner child only ever sees the one its probe retained.
pub(super) const TARGET_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_ID";
pub(super) const TARGET_DEVICE_PROBE_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_PROBE_ID";
pub(super) const TARGET_DEVICE_TARGET_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_TARGET";
pub(super) const TARGET_DEVICE_TIMESTEP_BITS_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_TIMESTEP_BITS";

/// Exact target-runner facts retained by an available target-device probe.
///
/// This configuration is evidence that a probe selected one runner and one
/// device. The target runtime request passes the timestep from this
/// configuration, and its projection verifies the reported bits against the
/// retained authority. The configuration does not assert that the runner is
/// available on hosts where target-device preflight is unavailable.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetDeviceConfiguration {
    target: PlatformTarget,
    probe_id: String,
    runner: PathBuf,
    runner_byte_length: u64,
    runner_digest: Sha256Digest,
    device_id: String,
    adb_directory: Option<PathBuf>,
    timestep_seconds_bits: u32,
}

impl TargetDeviceConfiguration {
    #[must_use]
    pub const fn target(&self) -> PlatformTarget {
        self.target
    }

    #[must_use]
    pub fn probe_id(&self) -> &str {
        &self.probe_id
    }

    #[must_use]
    pub fn runner(&self) -> &Path {
        &self.runner
    }

    #[must_use]
    pub const fn runner_byte_length(&self) -> u64 {
        self.runner_byte_length
    }

    #[must_use]
    pub const fn runner_digest(&self) -> &Sha256Digest {
        &self.runner_digest
    }

    #[must_use]
    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    #[must_use]
    pub const fn timestep_seconds(&self) -> f32 {
        f32::from_bits(self.timestep_seconds_bits)
    }

    #[must_use]
    pub const fn timestep_seconds_bits(&self) -> u32 {
        self.timestep_seconds_bits
    }

    pub(super) fn require_exact_runner(&self, command: &Command) -> Result<(), String> {
        if command.get_program() == OsStr::new(&self.runner) {
            Ok(())
        } else {
            Err(format!(
                "target-device child program `{}` does not match retained runner `{}`",
                command.get_program().to_string_lossy(),
                self.runner.display()
            ))
        }
    }

    pub(super) fn apply_environment(&self, command: &mut Command) -> Result<(), String> {
        command
            .env(TARGET_DEVICE_TARGET_ENV, self.target.as_str())
            .env(TARGET_DEVICE_PROBE_ENV, &self.probe_id)
            .env(TARGET_DEVICE_ID_ENV, &self.device_id)
            .env(
                TARGET_DEVICE_TIMESTEP_BITS_ENV,
                format!("{:#010x}", self.timestep_seconds_bits),
            );
        // The runner reaches adb and xcrun through PATH: the Android SDK's own
        // platform-tools for Android, the system directories alone for iOS.
        match self.target {
            PlatformTarget::Android => {
                let adb_directory = self
                    .adb_directory
                    .as_ref()
                    .ok_or_else(|| "Android target-device configuration retained no Android SDK adb".to_owned())?;
                set_controlled_command_path(command, std::slice::from_ref(adb_directory))
            }
            PlatformTarget::Ios => set_controlled_command_path(command, &[]),
            _ => Ok(()),
        }
    }
}

pub(super) fn configuration_from_lease(
    expected_target: PlatformTarget,
    lease: &CapabilityProbeLease,
    timestep_seconds_bits: u32,
) -> Result<TargetDeviceConfiguration, String> {
    if lease.capability() != ScenarioCapability::TargetDevice {
        return Err(format!(
            "platform-build target `{expected_target}` retained `{}`, not `target-device`",
            lease.capability().as_str()
        ));
    }
    let owner = lease.target_device()?;
    if owner.target() != expected_target {
        return Err(format!(
            "platform-build target `{expected_target}` retained target-device facts for \
             `{}`",
            owner.target()
        ));
    }
    Ok(TargetDeviceConfiguration {
        target: owner.target(),
        probe_id: lease.probe_id().to_owned(),
        runner: owner.runner_path().to_path_buf(),
        runner_byte_length: owner.runner_byte_length(),
        runner_digest: owner.runner_digest().clone(),
        device_id: owner.device_id().to_owned(),
        adb_directory: owner.adb_directory().map(Path::to_path_buf),
        timestep_seconds_bits,
    })
}
