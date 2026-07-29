use super::*;
use crate::contract::{
    DOTNET_CAPABILITY_ENV, GPU_CAPABILITY_ENV, NATIVE_FFI_CAPABILITY_ENV,
    TARGET_DEVICE_CAPABILITY_ENV,
};

fn requirement(
    capability: ScenarioCapability,
    environment_variable: &'static str,
) -> RunnerCapability {
    RunnerCapability {
        capability,
        environment_variable,
        required_value: "1",
    }
}

fn gpu_lease() -> CapabilityProbeLease {
    CapabilityProbeLease::from_probe(
        ScenarioCapability::Gpu,
        "wgpu-adapter",
        CapabilityProbeFacts::Gpu {
            backend_id: 1,
            backend_name: "metal".to_owned(),
            adapter_backend_index: 0,
            adapter_name: "Metal adapter".to_owned(),
            device_class: acacia_gpu::DeviceClass::Integrated,
            vendor_id: None,
            device_id: None,
            driver: None,
            selection_attempt_count: 1,
        },
        std::cell::Cell::new(7),
    )
    .unwrap()
}

#[test]
fn mixed_probe_inventory_preserves_typed_outcomes_and_failure_precedence() {
    let requirements = [
        requirement(ScenarioCapability::Gpu, GPU_CAPABILITY_ENV),
        requirement(ScenarioCapability::NativeFfi, NATIVE_FFI_CAPABILITY_ENV),
        requirement(ScenarioCapability::Dotnet, DOTNET_CAPABILITY_ENV),
    ];
    let mut probes = CapabilityProbeRegistry::default();
    probes.register_available(gpu_lease()).unwrap();
    probes
        .register_unavailable(
            ScenarioCapability::NativeFfi,
            "native-loader",
            "library was not found",
        )
        .unwrap();
    probes
        .register_failed(
            ScenarioCapability::Dotnet,
            "coreclr-host",
            "host returned an invalid version",
        )
        .unwrap();

    let summary = preflight_runner_capability_values(&requirements, &probes, |_| Some("1".into()));
    assert_eq!(summary.status(), CapabilityPreflightStatus::Failed);
    assert!(!summary.qualifies_execution());
    assert_eq!(
        summary
            .outcomes()
            .iter()
            .map(CapabilityPreflightOutcome::status)
            .collect::<Vec<_>>(),
        vec![
            CapabilityPreflightStatus::Available,
            CapabilityPreflightStatus::Unavailable,
            CapabilityPreflightStatus::Failed,
        ]
    );
    let CapabilityPreflightOutcome::Available { probe, .. } = &summary.outcomes()[0] else {
        panic!("GPU must retain its real probe lease");
    };
    assert_eq!(probe.probe_id(), "wgpu-adapter");
    assert_eq!(probe.facts().capability(), ScenarioCapability::Gpu);
    assert_eq!(
        summary.clone().require_available().unwrap_err().summary(),
        &summary
    );
}

#[test]
fn available_registration_requires_matching_closed_facts_and_is_duplicate_safe() {
    let mismatch = CapabilityProbeLease::from_probe(
        ScenarioCapability::NativeFfi,
        "wrong-probe",
        gpu_lease().facts().clone(),
        (),
    )
    .unwrap_err();
    assert!(mismatch.contains("not `native-ffi`"));

    let mut probes = CapabilityProbeRegistry::default();
    probes.register_available(gpu_lease()).unwrap();
    assert!(probes
        .register_failed(ScenarioCapability::Gpu, "second", "must not replace")
        .unwrap_err()
        .contains("more than one"));
    let summary = preflight_runner_capability_values(
        &[requirement(ScenarioCapability::Gpu, GPU_CAPABILITY_ENV)],
        &probes,
        |_| Some("1".into()),
    );
    assert_eq!(summary.status(), CapabilityPreflightStatus::Available);

    let lease = gpu_lease();
    let cloned = lease.clone();
    let first = lease.owner::<std::cell::Cell<i32>>().unwrap();
    let second = cloned.owner::<std::cell::Cell<i32>>().unwrap();
    assert!(Rc::ptr_eq(&first, &second));
    first.set(11);
    assert_eq!(second.get(), 11);
}

#[test]
fn target_device_missing_and_failed_preflights_never_qualify_execution() {
    let target_device = [requirement(
        ScenarioCapability::TargetDevice,
        TARGET_DEVICE_CAPABILITY_ENV,
    )];
    let missing = preflight_runner_capability_values(
        &target_device,
        &CapabilityProbeRegistry::default(),
        |_| None,
    );
    assert_eq!(missing.status(), CapabilityPreflightStatus::Unavailable);
    assert!(!missing.qualifies_execution());

    let mut failed_probe = CapabilityProbeRegistry::default();
    failed_probe
        .register_failed(
            ScenarioCapability::TargetDevice,
            "device-runner",
            "runner handshake failed",
        )
        .unwrap();
    let failed =
        preflight_runner_capability_values(&target_device, &failed_probe, |_| Some("1".into()));
    assert_eq!(failed.status(), CapabilityPreflightStatus::Failed);
    assert!(!failed.qualifies_execution());
}

#[cfg(unix)]
#[test]
fn non_unicode_runner_declaration_is_a_typed_failure() {
    use std::os::unix::ffi::OsStringExt as _;

    let summary = preflight_runner_capability_values(
        &[requirement(ScenarioCapability::Gpu, GPU_CAPABILITY_ENV)],
        &CapabilityProbeRegistry::default(),
        |_| Some(OsString::from_vec(vec![0xff])),
    );
    assert!(matches!(
        summary.outcomes(),
        [CapabilityPreflightOutcome::Failed {
            reason: CapabilityPreflightReason::RunnerDeclarationNotUnicode { .. },
            ..
        }]
    ));
}
