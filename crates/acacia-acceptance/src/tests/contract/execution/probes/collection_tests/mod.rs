use acacia_process_supervisor::ProcessContainmentGuarantee;

use super::*;
use crate::contract::{
    AcceptanceEnvironment, AutomationMode,
    execution::{
        COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID, CapabilityPreflightOutcome,
        CapabilityPreflightReason, CompleteDescendantContainmentFacts, ProcessContainmentBackend,
        preflight_runner_capability_values,
    },
};

const TEST_TARGET: ExecutionTarget =
    ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless);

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

fn register_complete_containment(registry: &mut CapabilityProbeRegistry) -> Result<(), String> {
    registry.register_available(
        CapabilityProbeLease::complete_descendant_containment_for_test(
            "complete-containment-control",
            || Some(ProcessContainmentGuarantee::CompleteDescendantTree),
        ),
    )
}

fn no_containment_backend_facts() -> CompleteDescendantContainmentFacts {
    CompleteDescendantContainmentFacts::new(
        ProcessContainmentGuarantee::CompleteDescendantTree,
        None,
        ProcessContainmentBackend::Unsupported,
        COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
    )
    .expect("synthetic no-backend containment facts must be valid")
}

fn outcome_for(
    summary: &crate::contract::execution::CapabilityPreflightSummary,
    capability: ScenarioCapability,
) -> &CapabilityPreflightOutcome {
    summary
        .outcomes()
        .iter()
        .find(|outcome| match outcome {
            CapabilityPreflightOutcome::Available { requirement, .. }
            | CapabilityPreflightOutcome::Unavailable { requirement, .. }
            | CapabilityPreflightOutcome::Failed { requirement, .. } => {
                requirement.capability == capability
            }
        })
        .expect("requested capability must have one preflight outcome")
}

#[test]
fn complete_containment_is_qualified_first_and_all_probes_then_dispatch() {
    let requirements = [
        requirement(ScenarioCapability::WebToolchain, "TEST_WEB_TOOLCHAIN"),
        requirement(ScenarioCapability::Gpu, "TEST_GPU"),
        requirement(ScenarioCapability::UnixEditorHost, "TEST_UNIX_EDITOR_HOST"),
        requirement(
            ScenarioCapability::CompleteDescendantContainment,
            "TEST_CONTAINMENT",
        ),
        requirement(ScenarioCapability::NativeFfi, "TEST_NATIVE_FFI"),
        requirement(ScenarioCapability::Dotnet, "TEST_DOTNET"),
        requirement(
            ScenarioCapability::AndroidToolchain,
            "TEST_ANDROID_TOOLCHAIN",
        ),
        requirement(ScenarioCapability::TargetDevice, "TEST_TARGET_DEVICE"),
    ];
    let mut calls = Vec::new();
    collect_host_capability_probes_with(&requirements, TEST_TARGET, |capability, _, registry| {
        calls.push(capability);
        if capability == ScenarioCapability::CompleteDescendantContainment {
            register_complete_containment(registry)
        } else {
            registry.register_unavailable(
                capability,
                format!("{}-synthetic", capability.as_str()),
                "synthetic non-containment result",
            )
        }
    })
    .unwrap();

    assert_eq!(
        calls,
        vec![
            ScenarioCapability::CompleteDescendantContainment,
            ScenarioCapability::Gpu,
            ScenarioCapability::UnixEditorHost,
            ScenarioCapability::NativeFfi,
            ScenarioCapability::Dotnet,
            ScenarioCapability::AndroidToolchain,
            ScenarioCapability::WebToolchain,
            ScenarioCapability::TargetDevice,
        ]
    );
}

#[test]
fn missing_containment_backend_blocks_toolchain_dispatch_but_preserves_non_process_probes() {
    let requirements = [
        requirement(ScenarioCapability::WebToolchain, "TEST_WEB_TOOLCHAIN"),
        requirement(ScenarioCapability::Gpu, "TEST_GPU"),
        requirement(ScenarioCapability::UnixEditorHost, "TEST_UNIX_EDITOR_HOST"),
        requirement(
            ScenarioCapability::CompleteDescendantContainment,
            "TEST_CONTAINMENT",
        ),
        requirement(ScenarioCapability::NativeFfi, "TEST_NATIVE_FFI"),
        requirement(ScenarioCapability::Dotnet, "TEST_DOTNET"),
        requirement(
            ScenarioCapability::AndroidToolchain,
            "TEST_ANDROID_TOOLCHAIN",
        ),
        requirement(ScenarioCapability::TargetDevice, "TEST_TARGET_DEVICE"),
    ];
    let mut calls = Vec::new();
    let registry = collect_host_capability_probes_with(
        &requirements,
        TEST_TARGET,
        |capability, _, registry| {
            calls.push(capability);
            match capability {
                ScenarioCapability::CompleteDescendantContainment => registry
                    .register_insufficient_guarantee(
                        "insufficient-containment-control",
                        no_containment_backend_facts(),
                    ),
                ScenarioCapability::Gpu
                | ScenarioCapability::UnixEditorHost
                | ScenarioCapability::NativeFfi
                | ScenarioCapability::Dotnet
                | ScenarioCapability::TargetDevice => registry.register_unavailable(
                    capability,
                    format!("synthetic-{}", capability.as_str()),
                    "synthetic non-process probe result",
                ),
                ScenarioCapability::AndroidToolchain
                | ScenarioCapability::BareToolchain
                | ScenarioCapability::WebToolchain => {
                    panic!("a subprocess-spawning toolchain probe must not be dispatched")
                }
                ScenarioCapability::Nativeaot => {
                    panic!("unrequested capability must not be dispatched")
                }
            }
        },
    )
    .unwrap();

    assert_eq!(
        calls,
        vec![
            ScenarioCapability::CompleteDescendantContainment,
            ScenarioCapability::Gpu,
            ScenarioCapability::UnixEditorHost,
            ScenarioCapability::NativeFfi,
            ScenarioCapability::Dotnet,
            ScenarioCapability::TargetDevice,
        ]
    );
    let summary =
        preflight_runner_capability_values(&requirements, &registry, |_| Some("1".into()));
    assert!(matches!(
        outcome_for(&summary, ScenarioCapability::CompleteDescendantContainment),
        CapabilityPreflightOutcome::Unavailable {
            reason: CapabilityPreflightReason::InsufficientGuarantee { .. },
            ..
        }
    ));
    for (capability, expected_probe_id) in [
        (
            ScenarioCapability::AndroidToolchain,
            ANDROID_TOOLCHAIN_PROBE_ID,
        ),
        (ScenarioCapability::WebToolchain, WEB_TOOLCHAIN_PROBE_ID),
    ] {
        let CapabilityPreflightOutcome::Unavailable {
            reason: CapabilityPreflightReason::ProbeUnavailable { probe_id, reason },
            ..
        } = outcome_for(&summary, capability)
        else {
            panic!("gated toolchain probe must have a typed unavailable result");
        };
        assert_eq!(probe_id, expected_probe_id);
        assert!(reason.contains("was not dispatched"));
        assert!(reason.contains("insufficient guarantee"));
        assert!(reason.contains("unsupported"));
    }
}

#[test]
fn unavailable_and_failed_containment_each_block_toolchain_dispatch() {
    for (failed, expected_reason) in [(false, "was unavailable"), (true, "failed")] {
        let requirements = [
            requirement(
                ScenarioCapability::CompleteDescendantContainment,
                "TEST_CONTAINMENT",
            ),
            requirement(ScenarioCapability::WebToolchain, "TEST_WEB_TOOLCHAIN"),
        ];
        let mut calls = Vec::new();
        let registry = collect_host_capability_probes_with(
            &requirements,
            TEST_TARGET,
            |capability, _, registry| {
                calls.push(capability);
                assert_eq!(
                    capability,
                    ScenarioCapability::CompleteDescendantContainment,
                    "Web toolchain probe must not be dispatched"
                );
                if failed {
                    registry.register_failed(
                        capability,
                        "containment-control",
                        "synthetic control failure",
                    )
                } else {
                    registry.register_unavailable(
                        capability,
                        "containment-control",
                        "synthetic control absence",
                    )
                }
            },
        )
        .unwrap();
        assert_eq!(
            calls,
            vec![ScenarioCapability::CompleteDescendantContainment]
        );

        let summary =
            preflight_runner_capability_values(&requirements, &registry, |_| Some("1".into()));
        let CapabilityPreflightOutcome::Unavailable {
            reason: CapabilityPreflightReason::ProbeUnavailable { reason, .. },
            ..
        } = outcome_for(&summary, ScenarioCapability::WebToolchain)
        else {
            panic!("blocked Web toolchain probe must be unavailable");
        };
        assert!(reason.contains(expected_reason));
    }
}

#[test]
fn missing_containment_result_fails_before_any_other_probe_dispatch() {
    let requirements = [
        requirement(
            ScenarioCapability::CompleteDescendantContainment,
            "TEST_CONTAINMENT",
        ),
        requirement(ScenarioCapability::Gpu, "TEST_GPU"),
        requirement(ScenarioCapability::WebToolchain, "TEST_WEB_TOOLCHAIN"),
    ];
    let mut calls = Vec::new();
    let error =
        collect_host_capability_probes_with(&requirements, TEST_TARGET, |capability, _, _| {
            calls.push(capability);
            Ok(())
        })
        .unwrap_err();

    assert_eq!(
        calls,
        vec![ScenarioCapability::CompleteDescendantContainment]
    );
    assert_eq!(
        error,
        HostCapabilityProbeCollectionError::ProbeRegistration {
            capability: ScenarioCapability::CompleteDescendantContainment,
            reason: "containment probe returned without registering a typed result".to_owned(),
        }
    );
}
