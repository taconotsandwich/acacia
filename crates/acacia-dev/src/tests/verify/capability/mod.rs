use super::*;
use crate::verify::evidence::{EvidencePolicy, RequiredCapability};

fn target_device_step() -> Step {
    Step::command(
        "fixture.target-device",
        "target-device fixture",
        "true",
        Vec::new(),
    )
    .with_env("ACACIA_REQUIRE_TARGET_DEVICE", "1")
}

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
        (
            RequiredCapabilityKind::LinuxNetworkIsolation,
            "linux-network-isolation",
        ),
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
        RequiredCapabilityKind::LinuxNetworkIsolation,
    ] {
        assert_eq!(
            preflight_with(capability, || panic!("unexpected GPU probe"), || Ok(()),),
            CapabilityPreflight::Ready
        );
    }
}

#[test]
fn network_isolation_probe_failure_is_unavailable() {
    let CapabilityPreflight::Unavailable(reason) = preflight_with(
        RequiredCapabilityKind::LinuxNetworkIsolation,
        || panic!("unexpected GPU probe"),
        || Err("injected netem denial".to_string()),
    ) else {
        panic!("network isolation probe failure must be unavailable");
    };
    assert!(reason.contains("injected netem denial"));
}

#[test]
fn configured_target_device_capability_is_ready() {
    let root = tempfile::tempdir().unwrap();
    let result = target_device_step().validate_required_artifacts_and_capability_with(
        root.path(),
        || panic!("unexpected GPU probe"),
        || panic!("unexpected network probe"),
        |name| match name {
            TARGET_DEVICE_RUNNER_PATH_ENV | TARGET_DEVICE_ID_ENV => Some(OsString::new()),
            _ => panic!("unexpected environment lookup: {name}"),
        },
    );

    assert!(result.is_ok());
}

#[test]
fn unconfigured_target_device_capability_is_unavailable() {
    let root = tempfile::tempdir().unwrap();
    let Err(StepOutcome::Unavailable(reason)) = target_device_step()
        .validate_required_artifacts_and_capability_with(
            root.path(),
            || panic!("unexpected GPU probe"),
            || panic!("unexpected network probe"),
            |_| None,
        )
    else {
        panic!("an unconfigured target-device runner must be unavailable");
    };

    assert!(reason.contains(TARGET_DEVICE_RUNNER_PATH_ENV));
    assert!(reason.contains(TARGET_DEVICE_ID_ENV));
}

#[test]
fn target_device_runner_without_device_id_fails() {
    let root = tempfile::tempdir().unwrap();
    let Err(StepOutcome::Failed(reason)) = target_device_step()
        .validate_required_artifacts_and_capability_with(
            root.path(),
            || panic!("unexpected GPU probe"),
            || panic!("unexpected network probe"),
            |name| (name == TARGET_DEVICE_RUNNER_PATH_ENV).then(OsString::new),
        )
    else {
        panic!("a target-device runner without a device ID must fail");
    };

    assert!(reason.contains(TARGET_DEVICE_ID_ENV));
}

#[test]
fn target_device_id_without_runner_fails() {
    let root = tempfile::tempdir().unwrap();
    let Err(StepOutcome::Failed(reason)) = target_device_step()
        .validate_required_artifacts_and_capability_with(
            root.path(),
            || panic!("unexpected GPU probe"),
            || panic!("unexpected network probe"),
            |name| (name == TARGET_DEVICE_ID_ENV).then(OsString::new),
        )
    else {
        panic!("a target-device ID without a runner must fail");
    };

    assert!(reason.contains(TARGET_DEVICE_RUNNER_PATH_ENV));
}

#[test]
fn steps_without_target_device_marker_do_not_read_target_device_environment() {
    let root = tempfile::tempdir().unwrap();
    let step = Step::command("fixture.command", "command fixture", "true", Vec::new());

    assert!(step
        .validate_required_artifacts_and_capability_with(
            root.path(),
            || panic!("unexpected GPU probe"),
            || panic!("unexpected network probe"),
            |_| panic!("unexpected target-device environment lookup"),
        )
        .is_ok());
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
    let Err(StepOutcome::Failed(reason)) = step.validate_required_artifacts_and_capability_with(
        root.path(),
        || panic!("GPU probe must not run before required artifact validation"),
        || panic!("network probe must not run before required artifact validation"),
        |_| panic!("environment lookup must not run before required artifact validation"),
    ) else {
        panic!("missing required artifact must fail");
    };
    assert!(reason.contains("required artifact is invalid"));
    assert!(reason.contains("target/missing-fixture"));
}
