use std::{collections::BTreeMap, path::Path, sync::OnceLock};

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
        self.validate_required_artifacts_and_capability_with(root, || cached_gpu_probe(self))
    }

    fn validate_required_artifacts_and_capability_with(
        &self,
        root: &Path,
        gpu_probe: impl FnOnce() -> Result<(), GpuProbeFailure>,
    ) -> Result<BTreeMap<String, String>, StepOutcome> {
        let digests =
            snapshot_artifact_digests(root, &self.required_artifacts).map_err(|reason| {
                StepOutcome::Failed(format!("required artifact is invalid: {reason}"))
            })?;
        let outcome = self
            .evidence_policy
            .required_capability()
            .and_then(|capability| preflight_with(capability, gpu_probe).into_outcome());
        match outcome {
            Some(outcome) => Err(outcome),
            None => Ok(digests),
        }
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
mod tests {
    use super::*;
    use crate::verify::evidence::{EvidencePolicy, RequiredCapability};

    #[test]
    fn capability_names_are_closed_and_canonical() {
        let names = [
            (RequiredCapabilityKind::GpuAdapter, "gpu-adapter"),
            (
                RequiredCapabilityKind::AudioOutputDevice,
                "audio-output-device",
            ),
            (RequiredCapabilityKind::MetalToolchain, "metal-toolchain"),
            (RequiredCapabilityKind::LinuxKdeGui, "linux-kde-gui"),
            (RequiredCapabilityKind::MacOsGui, "macos-gui"),
            (
                RequiredCapabilityKind::MacOsCodesignHdiutil,
                "macos-codesign-hdiutil",
            ),
            (RequiredCapabilityKind::UnixTar, "unix-tar"),
            (RequiredCapabilityKind::LinuxX86_64Host, "linux-x86_64-host"),
        ];
        for (capability, name) in names {
            assert_eq!(capability.as_str(), name);
        }
    }

    #[test]
    fn only_adapter_absence_is_unavailable() {
        let failure = GpuProbeFailure::new(
            GpuProbeFailureClass::AdapterUnavailable,
            "injected missing adapter",
        );
        let CapabilityPreflight::Unavailable(reason) = classify_gpu_adapter(Err(failure)) else {
            panic!("adapter absence must be unavailable");
        };
        assert!(reason.contains("class=adapter-unavailable"));
        assert!(reason.contains("injected missing adapter"));
    }

    #[test]
    fn probe_and_initialization_defects_are_failures() {
        for class in [
            GpuProbeFailureClass::BackendUnavailable,
            GpuProbeFailureClass::AdapterEnumerationFailed,
            GpuProbeFailureClass::DeviceRequestFailed,
            GpuProbeFailureClass::InitializationFailed,
        ] {
            let failure = GpuProbeFailure::new(class, "injected probe defect");
            let CapabilityPreflight::Failed(reason) = classify_gpu_adapter(Err(failure)) else {
                panic!("{class:?} must fail");
            };
            assert!(reason.contains(class.as_str()));
            assert!(reason.contains("injected probe defect"));
        }
    }

    #[test]
    fn successful_gpu_probe_runs_the_child_test() {
        assert_eq!(classify_gpu_adapter(Ok(())), CapabilityPreflight::Ready);
        assert_eq!(CapabilityPreflight::Ready.into_outcome(), None);
    }

    #[test]
    fn non_gpu_capabilities_do_not_invoke_the_gpu_probe() {
        for capability in [
            RequiredCapabilityKind::AudioOutputDevice,
            RequiredCapabilityKind::MetalToolchain,
            RequiredCapabilityKind::LinuxKdeGui,
            RequiredCapabilityKind::MacOsGui,
            RequiredCapabilityKind::MacOsCodesignHdiutil,
            RequiredCapabilityKind::UnixTar,
            RequiredCapabilityKind::LinuxX86_64Host,
        ] {
            assert_eq!(
                preflight_with(capability, || panic!("unexpected GPU probe")),
                CapabilityPreflight::Ready
            );
        }
    }

    #[test]
    fn required_artifact_failure_precedes_gpu_unavailability() {
        let root = tempfile::tempdir().unwrap();
        let step = Step::command("fixture.gpu", "GPU fixture", "true", Vec::new())
            .with_evidence(EvidencePolicy::RequiredCapability(RequiredCapability {
                capability: RequiredCapabilityKind::GpuAdapter,
                oracle: Box::new(EvidencePolicy::MaintenanceCommand),
            }))
            .requiring_workspace_executable("target/missing-fixture");
        let Err(StepOutcome::Failed(reason)) = step
            .validate_required_artifacts_and_capability_with(root.path(), || {
                panic!("GPU probe must not run before required artifact validation")
            })
        else {
            panic!("missing required artifact must fail");
        };
        assert!(reason.contains("required artifact is invalid"));
        assert!(reason.contains("target/missing-fixture"));
    }
}
