use std::{ffi::OsStr, process::Command};

use crate::{CapabilityProbeFacts, CapabilityProbeLease, PlatformTarget, ScenarioCapability};

pub(super) const TARGET_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_ID";
pub(super) const TARGET_DEVICE_PROBE_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_PROBE_ID";
pub(super) const TARGET_DEVICE_TARGET_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_TARGET";
pub(super) const TARGET_DEVICE_TIMESTEP_BITS_ENV: &str =
    "ACACIA_ACCEPTANCE_TARGET_DEVICE_TIMESTEP_BITS";

/// Exact target-runner facts retained by an available target-device probe.
///
/// This configuration is evidence that a probe selected one runner and one
/// device. The timestep is the adapter control that a later runner binding must
/// pass and verify from target evidence; retaining it is not proof that a target
/// consumed it. The configuration does not assert that the runner is available
/// on hosts where target-device preflight is unavailable.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetDeviceConfiguration {
    target: PlatformTarget,
    probe_id: String,
    runner: String,
    device_id: String,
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
    pub fn runner(&self) -> &str {
        &self.runner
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
                self.runner
            ))
        }
    }

    pub(super) fn apply_environment(&self, command: &mut Command) {
        command
            .env(TARGET_DEVICE_TARGET_ENV, self.target.as_str())
            .env(TARGET_DEVICE_PROBE_ENV, &self.probe_id)
            .env(TARGET_DEVICE_ID_ENV, &self.device_id)
            .env(
                TARGET_DEVICE_TIMESTEP_BITS_ENV,
                format!("{:#010x}", self.timestep_seconds_bits),
            );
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
    let CapabilityProbeFacts::TargetDevice {
        target,
        runner,
        device_id,
    } = lease.facts()
    else {
        return Err(format!(
            "platform-build target `{expected_target}` retained target-device lease with \
             non-target-device facts"
        ));
    };
    if *target != expected_target {
        return Err(format!(
            "platform-build target `{expected_target}` retained target-device facts for \
             `{target}`"
        ));
    }
    Ok(TargetDeviceConfiguration {
        target: *target,
        probe_id: lease.probe_id().to_owned(),
        runner: runner.clone(),
        device_id: device_id.clone(),
        timestep_seconds_bits,
    })
}
