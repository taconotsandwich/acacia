use std::path::PathBuf;

use super::{
    ANDROID_TARGET_DEVICE_PROBE_ID, ConcreteProbeResult, ExecutionTarget,
    IOS_TARGET_DEVICE_PROBE_ID, TargetDeviceOwner, WINDOWS_TARGET_DEVICE_PROBE_ID,
    android::android_adb,
    toolchain::{HostProbeSystem, ProbeIssue, ProbeSystem},
};
use crate::{
    ANDROID_DEVICE_ID_ENV, IOS_DEVICE_ID_ENV, PlatformTarget, TARGET_DEVICE_RUNNER_PATH_ENV,
    WINDOWS_DEVICE_ID_ENV,
};

pub(super) fn target_device_probe(
    execution_target: ExecutionTarget,
) -> Result<(&'static str, ConcreteProbeResult<TargetDeviceOwner>), String> {
    target_device_probe_with(execution_target, &HostProbeSystem)
}

pub(super) fn target_device_probe_with(
    execution_target: ExecutionTarget,
    system: &impl ProbeSystem,
) -> Result<(&'static str, ConcreteProbeResult<TargetDeviceOwner>), String> {
    let (target, probe_id, target_name, device_id_env) = target_identity(execution_target)?;
    let runner = system.var_os(TARGET_DEVICE_RUNNER_PATH_ENV);
    let device_id = system.var_os(device_id_env);
    let (runner, device_id) = match (runner, device_id) {
        (None, None) => {
            return Ok((
                probe_id,
                ConcreteProbeResult::Unavailable {
                    reason: format!(
                        "{target_name} actual-target runner is unavailable; \
                         {TARGET_DEVICE_RUNNER_PATH_ENV} and {device_id_env} are not \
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
                         {TARGET_DEVICE_RUNNER_PATH_ENV} without {device_id_env}"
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
                         {device_id_env} without {TARGET_DEVICE_RUNNER_PATH_ENV}"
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
                        "{target_name} {device_id_env} must be nonempty and have no surrounding \
                         whitespace"
                    ),
                },
            ));
        }
        Err(_) => {
            return Ok((
                probe_id,
                ConcreteProbeResult::Failed {
                    reason: format!("{target_name} {device_id_env} must be valid UTF-8"),
                },
            ));
        }
    };
    // A configured Android device without the SDK's own adb is a broken
    // configuration rather than an absent one, so every SDK issue fails.
    let adb = match target {
        PlatformTarget::Android => match android_adb(system) {
            Ok(adb) => Some(adb),
            Err(ProbeIssue::Unavailable(reason) | ProbeIssue::Failed(reason)) => {
                return Ok((
                    probe_id,
                    ConcreteProbeResult::Failed {
                        reason: format!(
                            "{target_name} target-device configuration failed: {reason}"
                        ),
                    },
                ));
            }
        },
        _ => None,
    };
    let owner = match TargetDeviceOwner::capture(target, PathBuf::from(runner), device_id, adb) {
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
) -> Result<(PlatformTarget, &'static str, &'static str, &'static str), String> {
    match execution_target.platform_target() {
        Some(PlatformTarget::Windows) => Ok((
            PlatformTarget::Windows,
            WINDOWS_TARGET_DEVICE_PROBE_ID,
            "Windows",
            WINDOWS_DEVICE_ID_ENV,
        )),
        Some(PlatformTarget::Ios) => Ok((
            PlatformTarget::Ios,
            IOS_TARGET_DEVICE_PROBE_ID,
            "iOS",
            IOS_DEVICE_ID_ENV,
        )),
        Some(PlatformTarget::Android) => Ok((
            PlatformTarget::Android,
            ANDROID_TARGET_DEVICE_PROBE_ID,
            "Android",
            ANDROID_DEVICE_ID_ENV,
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
#[path = "../../../tests/contract/execution/probes/target_device/mod.rs"]
mod tests;
