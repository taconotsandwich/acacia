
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
