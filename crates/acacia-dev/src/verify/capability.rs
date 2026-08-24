use std::{collections::BTreeMap, ffi::OsString, path::Path, sync::OnceLock};

use acacia_gpu::{
    test_helpers::{GpuProbeFailure, GpuProbeFailureClass},
    DeviceClass, GpuDevice, GpuError, SoftwareAdapterPolicy,
};

use crate::ui_session::ui_session_unavailable;

use super::{
    artifact::snapshot_artifact_digests,
    report::StepOutcome,
    step::{Step, StepKind},
    step_support::host_unavailable,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum RequiredCapabilityKind {
    GpuAdapter,
    AudioOutputDevice,
    MetalToolchain,
    LinuxKdeGui,
    MacOsGui,
    MacOsCodesignHdiutil,
    UnixTar,
    LinuxX86_64Host,
}

impl RequiredCapabilityKind {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::GpuAdapter => "gpu-adapter",
            Self::AudioOutputDevice => "audio-output-device",
            Self::MetalToolchain => "metal-toolchain",
            Self::LinuxKdeGui => "linux-kde-gui",
            Self::MacOsGui => "macos-gui",
            Self::MacOsCodesignHdiutil => "macos-codesign-hdiutil",
            Self::UnixTar => "unix-tar",
            Self::LinuxX86_64Host => "linux-x86_64-host",
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
enum CapabilityPreflight {
    Ready,
    Unavailable(String),
    Failed(String),
}

static HARDWARE_GPU_ADAPTER_PREFLIGHT: OnceLock<Result<(), GpuProbeFailure>> = OnceLock::new();
static SOFTWARE_GPU_ADAPTER_PREFLIGHT: OnceLock<Result<(), GpuProbeFailure>> = OnceLock::new();
const TARGET_DEVICE_RUNNER_PATH_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_RUNNER_PATH";
const TARGET_DEVICE_ID_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_DEVICE_ID";

impl CapabilityPreflight {
    fn into_outcome(self) -> Option<StepOutcome> {
        match self {
            Self::Ready => None,
            Self::Unavailable(reason) => Some(StepOutcome::Unavailable(reason)),
            Self::Failed(reason) => Some(StepOutcome::Failed(reason)),
        }
    }
}

impl Step {
    pub(crate) fn unavailable_reason(&self) -> Option<String> {
        match self.kind {
            StepKind::Command => None,
            StepKind::HostRequired(platform) => host_unavailable(platform),
            StepKind::UiSessionRequired(platform) => ui_session_unavailable(platform),
        }
    }

    pub(super) fn validate_required_artifacts_and_capability(
        &self,
        root: &Path,
    ) -> Result<BTreeMap<String, String>, StepOutcome> {
        self.validate_required_artifacts_and_capability_with(
            root,
            || cached_gpu_probe(self),
            std::env::var_os,
        )
    }

    fn validate_required_artifacts_and_capability_with(
        &self,
        root: &Path,
        gpu_probe: impl FnOnce() -> Result<(), GpuProbeFailure>,
        mut environment: impl FnMut(&'static str) -> Option<OsString>,
    ) -> Result<BTreeMap<String, String>, StepOutcome> {
        let digests =
            snapshot_artifact_digests(root, &self.required_artifacts).map_err(|reason| {
                StepOutcome::Failed(format!("required artifact is invalid: {reason}"))
            })?;
        if let Some(outcome) = self
            .evidence_policy
            .required_capability()
            .and_then(|capability| preflight_with(capability, gpu_probe).into_outcome())
        {
            return Err(outcome);
        }
        // The verifier claims ACACIA_REQUIRE_TARGET_DEVICE to the acceptance
        // harness, so it first checks for a host runner; optional peripherals
        // are unavailable when absent rather than failed.
        if self.requires_target_device() {
            if let Some(outcome) = preflight_target_device(&mut environment).into_outcome() {
                return Err(outcome);
            }
        }
        Ok(digests)
    }
}

fn preflight_target_device(
    environment: &mut impl FnMut(&'static str) -> Option<OsString>,
) -> CapabilityPreflight {
    match (
        environment(TARGET_DEVICE_RUNNER_PATH_ENV),
        environment(TARGET_DEVICE_ID_ENV),
    ) {
        (Some(_), Some(_)) => CapabilityPreflight::Ready,
        (None, None) => CapabilityPreflight::Unavailable(format!(
            "required target-device capability is unavailable: {TARGET_DEVICE_RUNNER_PATH_ENV} \
             and {TARGET_DEVICE_ID_ENV} are not configured"
        )),
        (Some(_), None) => CapabilityPreflight::Failed(format!(
            "target-device capability preflight failed: {TARGET_DEVICE_ID_ENV} is not configured"
        )),
        (None, Some(_)) => CapabilityPreflight::Failed(format!(
            "target-device capability preflight failed: {TARGET_DEVICE_RUNNER_PATH_ENV} is not \
             configured"
        )),
    }
}

fn cached_gpu_probe(step: &Step) -> Result<(), GpuProbeFailure> {
    match step
        .env
        .iter()
        .find(|(key, _)| *key == "ACACIA_GPU_TEST_ADAPTER")
        .map(|(_, value)| *value)
    {
        Some("hardware") => HARDWARE_GPU_ADAPTER_PREFLIGHT
            .get_or_init(|| probe_gpu_adapter("hardware"))
            .clone(),
        Some("software") => SOFTWARE_GPU_ADAPTER_PREFLIGHT
            .get_or_init(|| probe_gpu_adapter("software"))
            .clone(),
        _ => Err(GpuProbeFailure::new(
            GpuProbeFailureClass::InitializationFailed,
            "required GPU step has no valid adapter policy",
        )),
    }
}

fn preflight_with(
    capability: RequiredCapabilityKind,
    gpu_probe: impl FnOnce() -> Result<(), GpuProbeFailure>,
) -> CapabilityPreflight {
    match capability {
        RequiredCapabilityKind::GpuAdapter => classify_gpu_adapter(gpu_probe()),
        RequiredCapabilityKind::AudioOutputDevice
        | RequiredCapabilityKind::MetalToolchain
        | RequiredCapabilityKind::LinuxKdeGui
        | RequiredCapabilityKind::MacOsGui
        | RequiredCapabilityKind::MacOsCodesignHdiutil
        | RequiredCapabilityKind::UnixTar
        | RequiredCapabilityKind::LinuxX86_64Host => CapabilityPreflight::Ready,
    }
}

fn probe_gpu_adapter(adapter: &'static str) -> Result<(), GpuProbeFailure> {
    let mut config = acacia_gpu::GraphicsConfig::default();
    let expected = match adapter {
        "hardware" => SoftwareAdapterPolicy::Forbid,
        "software" => SoftwareAdapterPolicy::Require,
        _ => unreachable!("validated GPU adapter policy"),
    };
    config.adapter.software = expected;
    GpuDevice::new_with_config(&config)
        .and_then(|device| {
            let selected = device.adapter_info().device_class;
            let valid = match expected {
                SoftwareAdapterPolicy::Forbid => selected != DeviceClass::Software,
                SoftwareAdapterPolicy::Require => selected == DeviceClass::Software,
            };
            if valid {
                Ok(device)
            } else {
                Err(GpuError::Command(format!(
                    "required {adapter} adapter, selected '{}' with class {selected:?}",
                    device.adapter_info().name
                )))
            }
        })
        .map(drop)
        .map_err(GpuProbeFailure::from)
}

fn classify_gpu_adapter(result: Result<(), GpuProbeFailure>) -> CapabilityPreflight {
    match result {
        Ok(()) => CapabilityPreflight::Ready,
        Err(failure) if failure.class == GpuProbeFailureClass::AdapterUnavailable => {
            CapabilityPreflight::Unavailable(format!(
                "required gpu-adapter capability is unavailable: {}",
                gpu_failure_detail(&failure)
            ))
        }
        Err(failure) => CapabilityPreflight::Failed(format!(
            "gpu-adapter capability preflight failed: {}",
            gpu_failure_detail(&failure)
        )),
    }
}

fn gpu_failure_detail(failure: &GpuProbeFailure) -> String {
    format!(
        "class={} backend={:?} adapter={:?} message={:?}",
        failure.class.as_str(),
        failure.backend_name,
        failure.adapter_name,
        failure.message
    )
}

#[cfg(test)]
#[path = "../tests/verify/capability/mod.rs"]
mod tests;
