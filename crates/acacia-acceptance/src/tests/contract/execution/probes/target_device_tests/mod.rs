use std::{collections::BTreeSet, ffi::OsString};

use super::toolchain::test_support::TestProbeSystem;
use super::*;
use crate::contract::{
    AcceptanceEnvironment, AutomationMode, PlatformTarget,
    execution::{
        CapabilityPreflightOutcome, CapabilityPreflightReason, CapabilityPreflightStatus,
        RunnerCapability, preflight_runner_capability_values, runner_capability,
    },
};

#[test]
fn collector_rejects_unsupported_capabilities_before_target_probe_dispatch() {
    let requirements = [
        RunnerCapability {
            capability: ScenarioCapability::TargetDevice,
            environment_variable: "TEST_TARGET_DEVICE",
            required_value: "1",
        },
        RunnerCapability {
            capability: ScenarioCapability::Nativeaot,
            environment_variable: "TEST_NATIVEAOT",
            required_value: "1",
        },
    ];
    let mut probe_calls = 0;
    let error = collect_host_capability_probes_with(
        &requirements,
        ExecutionTarget::for_platform(AutomationMode::Automated, PlatformTarget::Windows),
        |_, _, _| {
            probe_calls += 1;
            Ok(())
        },
    )
    .unwrap_err();

    assert_eq!(probe_calls, 0);
    assert_eq!(
        error,
        HostCapabilityProbeCollectionError::UnsupportedCapabilities {
            capabilities: vec![ScenarioCapability::Nativeaot],
        }
    );
}

#[test]
fn target_device_is_a_supported_probe_category_but_nativeaot_is_not() {
    assert!(is_supported_host_capability(
        ScenarioCapability::AndroidToolchain
    ));
    assert!(is_supported_host_capability(
        ScenarioCapability::WebToolchain
    ));
    assert!(is_supported_host_capability(
        ScenarioCapability::TargetDevice
    ));
    assert!(!is_supported_host_capability(ScenarioCapability::Nativeaot));
}

#[test]
fn tier_two_runtime_targets_have_distinct_unavailable_launch_outcomes() {
    let requirement = runner_capability(ScenarioCapability::TargetDevice);
    let cases = [
        (
            PlatformTarget::Windows,
            WINDOWS_TARGET_DEVICE_PROBE_ID,
            "Windows",
        ),
        (PlatformTarget::Ios, IOS_TARGET_DEVICE_PROBE_ID, "iOS"),
        (
            PlatformTarget::Android,
            ANDROID_TARGET_DEVICE_PROBE_ID,
            "Android",
        ),
    ];
    let mut observed_probe_ids = BTreeSet::new();
    let mut observed_reasons = BTreeSet::new();

    for (target, expected_probe_id, expected_target_name) in cases {
        let execution_target = ExecutionTarget::for_platform(AutomationMode::Automated, target);
        let (probe_id, result) = super::target_device::target_device_probe_with(
            execution_target,
            &TestProbeSystem::new("target-device-unavailable"),
        )
        .unwrap();
        assert_eq!(probe_id, expected_probe_id);
        let mut registry = CapabilityProbeRegistry::default();
        register_target_device_probe(&mut registry, probe_id, result).unwrap();
        let summary = preflight_runner_capability_values(&[requirement], &registry, |_| {
            Some(OsString::from("1"))
        });

        assert_eq!(summary.status(), CapabilityPreflightStatus::Unavailable);
        assert!(!summary.qualifies_execution());
        let [
            CapabilityPreflightOutcome::Unavailable {
                requirement: observed_requirement,
                reason: CapabilityPreflightReason::ProbeUnavailable { probe_id, reason },
            },
        ] = summary.outcomes()
        else {
            panic!("{expected_target_name} launch must have one typed unavailable outcome");
        };
        assert_eq!(observed_requirement, &requirement);
        assert_eq!(probe_id, expected_probe_id);
        assert!(reason.contains(expected_target_name));
        assert!(reason.contains("actual-target runner is unavailable"));
        assert!(reason.contains("cannot mark runtime execution passed"));
        observed_probe_ids.insert(probe_id.clone());
        observed_reasons.insert(reason.clone());
    }

    assert_eq!(observed_probe_ids.len(), 3);
    assert_eq!(observed_reasons.len(), 3);
}

#[test]
fn android_build_staging_cannot_supply_android_runtime_launch_evidence() {
    let requirement = runner_capability(ScenarioCapability::TargetDevice);
    let error = collect_host_capability_probes(
        &[requirement],
        ExecutionTarget::for_platform(AutomationMode::Automated, PlatformTarget::AndroidArm64),
    )
    .unwrap_err();

    assert_eq!(
        error,
        HostCapabilityProbeCollectionError::ProbeRegistration {
            capability: ScenarioCapability::TargetDevice,
            reason: "android-arm64 selects Android build staging, not Android runtime execution"
                .to_owned(),
        }
    );
}

#[test]
fn target_device_requires_an_actual_target_execution_partition() {
    let requirement = runner_capability(ScenarioCapability::TargetDevice);
    let error = collect_host_capability_probes(
        &[requirement],
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
    )
    .unwrap_err();

    assert_eq!(
        error,
        HostCapabilityProbeCollectionError::ProbeRegistration {
            capability: ScenarioCapability::TargetDevice,
            reason: "target-device launch requires an exact Windows, iOS, or Android execution \
                     target"
                .to_owned(),
        }
    );
}
