use crate::{
    CapabilityExecutionDecision, CapabilityPreflightOutcome, CapabilityPreflightReason,
    CapabilityPreflightStatus, CapabilityProbeFacts, CapabilityProbeLease, DOTNET_CAPABILITY_ENV,
    GPU_CAPABILITY_ENV, RunnerCapability, ScenarioCapability, ScenarioExecutionId,
    ScenarioTeardownPhase, ScenarioTeardownReport,
};

use super::model::{
    CapabilityDecision, CapabilityDecisionEvidence, CapabilityDecisionEvidenceError,
    ScenarioTeardownEvidence, ScenarioTeardownEvidenceError, ScenarioTeardownNotStartedKind,
};

pub(super) fn gpu_requirement() -> RunnerCapability {
    RunnerCapability {
        capability: ScenarioCapability::Gpu,
        environment_variable: GPU_CAPABILITY_ENV,
        required_value: "1",
    }
}

pub(super) fn available_gpu_decision() -> CapabilityDecisionEvidence {
    CapabilityDecisionEvidence::try_from_preflight(&available_outcome()).unwrap()
}

pub(super) fn available_gpu_execution_decision(
    execution_id: ScenarioExecutionId,
) -> CapabilityExecutionDecision {
    CapabilityExecutionDecision::for_test(execution_id, vec![available_outcome()])
}

fn available_outcome() -> CapabilityPreflightOutcome {
    let facts = CapabilityProbeFacts::Gpu {
        backend_id: 1,
        backend_name: "test-backend".to_owned(),
        adapter_backend_index: 0,
        adapter_name: "adapter".to_owned(),
        device_class: acacia_gpu::DeviceClass::Discrete,
        vendor_id: Some(0x1234),
        device_id: Some(0x5678),
        driver: Some("test-driver".to_owned()),
        selection_attempt_count: 1,
    };
    CapabilityPreflightOutcome::Available {
        requirement: gpu_requirement(),
        probe: CapabilityProbeLease::from_probe(
            ScenarioCapability::Gpu,
            "gpu-probe",
            facts,
            String::from("owned device"),
        )
        .unwrap(),
    }
}

pub(super) fn unavailable_gpu_execution_decision(
    execution_id: ScenarioExecutionId,
) -> CapabilityExecutionDecision {
    CapabilityExecutionDecision::for_test(execution_id, vec![unavailable_outcome()])
}

pub(super) fn failed_gpu_execution_decision(
    execution_id: ScenarioExecutionId,
) -> CapabilityExecutionDecision {
    CapabilityExecutionDecision::for_test(execution_id, vec![failed_outcome()])
}

fn dotnet_requirement() -> RunnerCapability {
    RunnerCapability {
        capability: ScenarioCapability::Dotnet,
        environment_variable: DOTNET_CAPABILITY_ENV,
        required_value: "1",
    }
}

fn unavailable_outcome() -> CapabilityPreflightOutcome {
    CapabilityPreflightOutcome::Unavailable {
        requirement: gpu_requirement(),
        reason: CapabilityPreflightReason::RunnerDeclarationMissing {
            environment_variable: GPU_CAPABILITY_ENV,
            required_value: "1",
        },
    }
}

fn failed_outcome() -> CapabilityPreflightOutcome {
    CapabilityPreflightOutcome::Failed {
        requirement: gpu_requirement(),
        reason: CapabilityPreflightReason::ProbeFailed {
            probe_id: "gpu-probe".to_owned(),
            reason: "device creation failed".to_owned(),
        },
    }
}

fn dotnet_unavailable_outcome() -> CapabilityPreflightOutcome {
    CapabilityPreflightOutcome::Unavailable {
        requirement: dotnet_requirement(),
        reason: CapabilityPreflightReason::RunnerDeclarationMissing {
            environment_variable: DOTNET_CAPABILITY_ENV,
            required_value: "1",
        },
    }
}

#[test]
fn capability_decision_preserves_available_probe_facts_without_a_lease() {
    let facts = CapabilityProbeFacts::Gpu {
        backend_id: 1,
        backend_name: "test-backend".to_owned(),
        adapter_backend_index: 0,
        adapter_name: "adapter".to_owned(),
        device_class: acacia_gpu::DeviceClass::Discrete,
        vendor_id: Some(0x1234),
        device_id: Some(0x5678),
        driver: Some("test-driver".to_owned()),
        selection_attempt_count: 1,
    };
    let evidence = available_gpu_decision();

    assert_eq!(evidence.status(), CapabilityPreflightStatus::Available);
    assert_eq!(evidence.requirement(), gpu_requirement());
    assert_eq!(
        evidence.decision(),
        &CapabilityDecision::Available {
            probe_id: "gpu-probe".to_owned(),
            facts,
        }
    );
}

#[test]
fn capability_decision_preserves_typed_unavailable_and_failed_reasons() {
    let unavailable =
        CapabilityDecisionEvidence::try_from_preflight(&unavailable_outcome()).unwrap();
    assert_eq!(unavailable.status(), CapabilityPreflightStatus::Unavailable);
    assert!(matches!(
        unavailable.decision(),
        CapabilityDecision::Unavailable {
            reason: CapabilityPreflightReason::RunnerDeclarationMissing { .. }
        }
    ));

    let failed = CapabilityDecisionEvidence::try_from_preflight(&failed_outcome()).unwrap();
    assert_eq!(failed.status(), CapabilityPreflightStatus::Failed);
    assert!(matches!(
        failed.decision(),
        CapabilityDecision::Failed {
            reason: CapabilityPreflightReason::ProbeFailed { .. }
        }
    ));
}

#[test]
fn capability_decision_rejects_status_reason_and_declaration_forgery() {
    let wrong_status = CapabilityPreflightOutcome::Unavailable {
        requirement: gpu_requirement(),
        reason: CapabilityPreflightReason::ProbeFailed {
            probe_id: "gpu-probe".to_owned(),
            reason: "failed".to_owned(),
        },
    };
    assert_eq!(
        CapabilityDecisionEvidence::try_from_preflight(&wrong_status).unwrap_err(),
        CapabilityDecisionEvidenceError::ReasonStatusMismatch
    );

    for (environment_variable, required_value) in [("FAKE_ENV", "1"), (GPU_CAPABILITY_ENV, "2")] {
        let wrong_declaration = CapabilityPreflightOutcome::Unavailable {
            requirement: gpu_requirement(),
            reason: CapabilityPreflightReason::RunnerDeclarationMissing {
                environment_variable,
                required_value,
            },
        };
        assert_eq!(
            CapabilityDecisionEvidence::try_from_preflight(&wrong_declaration).unwrap_err(),
            CapabilityDecisionEvidenceError::DeclarationBindingMismatch
        );
    }

    let empty_issue = CapabilityPreflightOutcome::Failed {
        requirement: gpu_requirement(),
        reason: CapabilityPreflightReason::ProbeFailed {
            probe_id: String::new(),
            reason: "failed".to_owned(),
        },
    };
    assert_eq!(
        CapabilityDecisionEvidence::try_from_preflight(&empty_issue).unwrap_err(),
        CapabilityDecisionEvidenceError::EmptyProbeIssue
    );
}

#[test]
fn capability_decision_rejects_noncanonical_requirements_and_foreign_leases() {
    for requirement in [
        RunnerCapability {
            capability: ScenarioCapability::Gpu,
            environment_variable: "FAKE_ENV",
            required_value: "1",
        },
        RunnerCapability {
            capability: ScenarioCapability::Gpu,
            environment_variable: GPU_CAPABILITY_ENV,
            required_value: "2",
        },
    ] {
        let outcome = CapabilityPreflightOutcome::Unavailable {
            requirement,
            reason: CapabilityPreflightReason::RunnerDeclarationMissing {
                environment_variable: requirement.environment_variable,
                required_value: requirement.required_value,
            },
        };
        assert_eq!(
            CapabilityDecisionEvidence::try_from_preflight(&outcome).unwrap_err(),
            CapabilityDecisionEvidenceError::NonCanonicalRequirement
        );
    }

    let gpu_facts = CapabilityProbeFacts::Gpu {
        backend_id: 1,
        backend_name: "test-backend".to_owned(),
        adapter_backend_index: 0,
        adapter_name: "adapter".to_owned(),
        device_class: acacia_gpu::DeviceClass::Discrete,
        vendor_id: None,
        device_id: None,
        driver: None,
        selection_attempt_count: 1,
    };
    let foreign_lease = CapabilityPreflightOutcome::Available {
        requirement: dotnet_requirement(),
        probe: CapabilityProbeLease::from_probe(
            ScenarioCapability::Gpu,
            "gpu-probe",
            gpu_facts,
            (),
        )
        .unwrap(),
    };
    assert_eq!(
        CapabilityDecisionEvidence::try_from_preflight(&foreign_lease).unwrap_err(),
        CapabilityDecisionEvidenceError::RequirementProbeCapabilityMismatch
    );
}

#[test]
fn teardown_evidence_preserves_completed_phase_failures() {
    let report = ScenarioTeardownReport::failed_for_test(
        ScenarioTeardownPhase::ReapProcesses,
        "runtime-child",
        "wait failed",
    );
    let evidence = ScenarioTeardownEvidence::completed(&report);

    assert!(!evidence.is_success());
    assert_eq!(evidence.phases(), report.phases());
    assert_eq!(
        evidence.failures().collect::<Vec<_>>(),
        report.failures().collect::<Vec<_>>()
    );
    assert_eq!(evidence.completed_report(), Some(&report));
}

#[test]
fn teardown_terminal_rows_do_not_fabricate_completed_phases() {
    let unavailable_decision =
        CapabilityDecisionEvidence::try_from_preflight(&unavailable_outcome()).unwrap();
    let evidence =
        ScenarioTeardownEvidence::capability_unavailable(vec![unavailable_decision]).unwrap();

    let ScenarioTeardownEvidence::NotStarted(not_started) = evidence else {
        panic!("capability-unavailable evidence must not claim completed teardown");
    };
    assert_eq!(
        not_started.kind(),
        ScenarioTeardownNotStartedKind::CapabilityUnavailable
    );
    assert_eq!(not_started.capability_decisions().len(), 1);

    let failed_decision =
        CapabilityDecisionEvidence::try_from_preflight(&failed_outcome()).unwrap();
    assert!(ScenarioTeardownEvidence::capability_unavailable(vec![failed_decision]).is_err());
    assert!(ScenarioTeardownEvidence::capability_failed(Vec::new()).is_err());

    assert!(matches!(
        ScenarioTeardownEvidence::disputed(),
        ScenarioTeardownEvidence::NotStarted(_)
    ));
    assert!(matches!(
        ScenarioTeardownEvidence::manual(),
        ScenarioTeardownEvidence::NotStarted(_)
    ));
}

#[test]
fn teardown_terminal_capabilities_are_canonical_and_unique() {
    let gpu = CapabilityDecisionEvidence::try_from_preflight(&unavailable_outcome()).unwrap();
    let dotnet =
        CapabilityDecisionEvidence::try_from_preflight(&dotnet_unavailable_outcome()).unwrap();

    let forward =
        ScenarioTeardownEvidence::capability_unavailable(vec![gpu.clone(), dotnet.clone()])
            .unwrap();
    let reversed =
        ScenarioTeardownEvidence::capability_unavailable(vec![dotnet, gpu.clone()]).unwrap();
    assert_eq!(forward, reversed);

    assert_eq!(
        ScenarioTeardownEvidence::capability_unavailable(vec![gpu.clone(), gpu]).unwrap_err(),
        ScenarioTeardownEvidenceError::DuplicateCapability(ScenarioCapability::Gpu)
    );
}

#[test]
fn successful_completed_teardown_is_distinct_from_not_started() {
    let report = ScenarioTeardownReport::successful_for_test();
    assert!(ScenarioTeardownEvidence::completed(&report).is_success());
    assert!(!ScenarioTeardownEvidence::manual().is_success());
}
