use std::{num::NonZeroUsize, path::PathBuf, time::Duration};

use acacia_validation::{EvidenceDigest, MutationId, MutationOutcome, NegativeControlId};

use crate::{FixtureIdentity, FixtureSourceKind, ScenarioAdapter, ScenarioTeardownFailure, ScenarioTeardownPhase};

use super::{
    artifact::{ScenarioArtifactId, ScenarioArtifactSet},
    failure::{
        HarnessContractCode, ProcessExitTerminal, ProcessFailureOutcomeView, ScenarioAdapterFailurePhase,
        ScenarioFailure, ScenarioFailureCategory, ScenarioFailureConstructionError, ScenarioFailureView,
        ScenarioStepErrorKind, ScenarioStepKind, ScenarioStepPhase,
    },
    model_tests::available_gpu_decision,
    observation::{
        AuthorityBindingError, ObservationEvaluationError, ObservationRequirement, ObservationSetContract,
        ObservationSetError, ObservationUnit, ObservationValue, ObservationValueKind,
    },
    observation_tests::{exact_contract, observation_id, observed},
};

fn fixture() -> FixtureIdentity {
    FixtureIdentity {
        name: "fixture".to_owned(),
        source_kind: FixtureSourceKind::Local,
        source_path: PathBuf::from("/tmp/fixture"),
        content_digest: EvidenceDigest::from_bytes(b"fixture"),
        files: Vec::new(),
    }
}

#[test]
fn evidence_inventory_failure_preserves_sorted_missing_identities() {
    let observations = vec![observation_id("missing.first"), observation_id("missing.second")];
    let controls = vec![NegativeControlId::parse("control.missing").unwrap()];
    let failure = ScenarioFailure::evidence_inventory(observations.clone(), controls.clone()).unwrap();

    assert_eq!(failure.category(), ScenarioFailureCategory::EvidenceInventory);
    let ScenarioFailureView::EvidenceInventory(inventory) = failure.view() else {
        panic!("expected evidence-inventory failure");
    };
    assert_eq!(inventory.missing_observations(), observations);
    assert_eq!(inventory.missing_negative_controls(), controls);
    assert_eq!(
        ScenarioFailure::evidence_inventory(Vec::new(), Vec::new()).unwrap_err(),
        ScenarioFailureConstructionError::EmptyEvidenceInventory
    );
    assert_eq!(
        ScenarioFailure::evidence_inventory(
            vec![observation_id("missing.second"), observation_id("missing.first")],
            Vec::new(),
        )
        .unwrap_err(),
        ScenarioFailureConstructionError::NonCanonicalEvidenceInventory
    );
}

fn typed_observation(actual: u64) -> super::TypedObservation {
    ObservationSetContract::new(vec![exact_contract(
        "value",
        ObservationRequirement::Required,
        ObservationUnit::Count,
        ObservationValue::U64(1),
    )])
    .unwrap()
    .finalize(
        vec![observed("value", ObservationUnit::Count, ObservationValue::U64(actual))],
        &ScenarioArtifactSet::default(),
    )
    .unwrap()
    .observations()[0]
        .clone()
}

#[test]
fn scenario_failure_preserves_step_identity_and_derives_display() {
    let failure = ScenarioFailure::step(
        ScenarioStepPhase::Background,
        ScenarioStepKind::Given,
        NonZeroUsize::new(42).unwrap(),
        "the reviewed fixture",
        ScenarioStepErrorKind::Assertion,
        "fixture digest differs",
    )
    .unwrap();

    assert_eq!(failure.category(), ScenarioFailureCategory::Step);
    let ScenarioFailureView::Step {
        phase,
        kind,
        source_line,
        text,
        error_kind,
        diagnostic,
    } = failure.view()
    else {
        panic!("step failure changed view");
    };
    assert_eq!(phase, ScenarioStepPhase::Background);
    assert_eq!(kind, ScenarioStepKind::Given);
    assert_eq!(source_line.get(), 42);
    assert_eq!(text, "the reviewed fixture");
    assert_eq!(error_kind, ScenarioStepErrorKind::Assertion);
    assert_eq!(diagnostic, "fixture digest differs");
    assert!(failure.to_string().contains("line 42"));
}

#[test]
fn every_free_text_failure_boundary_rejects_empty_values() {
    assert_eq!(
        ScenarioFailure::hook(
            super::ScenarioHookPhase::Before,
            super::ScenarioHookErrorKind::Execution,
            " ",
        )
        .unwrap_err(),
        ScenarioFailureConstructionError::EmptyDiagnostic
    );
    assert_eq!(
        ScenarioFailure::step(
            ScenarioStepPhase::Scenario,
            ScenarioStepKind::Then,
            NonZeroUsize::new(1).unwrap(),
            "",
            ScenarioStepErrorKind::Assertion,
            "failed",
        )
        .unwrap_err(),
        ScenarioFailureConstructionError::EmptyStepText
    );
    assert_eq!(
        ScenarioFailure::adapter(ScenarioAdapter::RuntimePlay, ScenarioAdapterFailurePhase::Readback, "",).unwrap_err(),
        ScenarioFailureConstructionError::EmptyDiagnostic
    );
    assert_eq!(
        ScenarioFailure::harness_contract(HarnessContractCode::parse("events.invalid").unwrap(), "",).unwrap_err(),
        ScenarioFailureConstructionError::EmptyDiagnostic
    );
}

#[test]
fn fixture_failure_rejects_matching_or_empty_bindings() {
    let expected = fixture();
    assert_eq!(
        ScenarioFailure::fixture_binding(
            expected.clone(),
            expected.source_kind,
            expected.name.clone(),
            Some(expected.content_digest.clone()),
        )
        .unwrap_err(),
        ScenarioFailureConstructionError::MatchingFixtureBinding
    );
    assert!(
        ScenarioFailure::fixture_binding(expected.clone(), expected.source_kind, expected.name.clone(), None).is_ok()
    );
    assert_eq!(
        ScenarioFailure::fixture_binding(expected, FixtureSourceKind::Shared, "", None).unwrap_err(),
        ScenarioFailureConstructionError::EmptyFixtureName
    );
}

#[test]
fn observation_failures_require_real_inventory_or_mismatch() {
    assert_eq!(
        ScenarioFailure::from_observation_set_error(ObservationSetError::Inventory {
            missing: Vec::new(),
            unexpected: Vec::new(),
            duplicate: Vec::new(),
        })
        .unwrap_err(),
        ScenarioFailureConstructionError::EmptyObservationInventory
    );

    assert_eq!(
        ScenarioFailure::observation_mismatch(typed_observation(1)).unwrap_err(),
        ScenarioFailureConstructionError::MatchingObservation
    );
    let mismatch = ScenarioFailure::observation_mismatch(typed_observation(2)).unwrap();
    let ScenarioFailureView::ObservationMismatch(observation) = mismatch.view() else {
        panic!("observation mismatch changed view");
    };
    assert_eq!(observation.id(), &observation_id("value"));
}

#[test]
fn observation_failure_rejects_noncanonical_inventory_payloads() {
    let alpha = observation_id("alpha");
    let beta = observation_id("beta");
    for error in [
        ObservationSetError::DuplicateContractIds(Vec::new()),
        ObservationSetError::DuplicateContractIds(vec![beta.clone(), alpha.clone()]),
        ObservationSetError::DuplicateContractIds(vec![alpha.clone(), alpha.clone()]),
        ObservationSetError::Inventory {
            missing: vec![beta.clone(), alpha.clone()],
            unexpected: Vec::new(),
            duplicate: Vec::new(),
        },
        ObservationSetError::Inventory {
            missing: vec![alpha.clone()],
            unexpected: vec![alpha.clone()],
            duplicate: Vec::new(),
        },
    ] {
        assert_eq!(
            ScenarioFailure::from_observation_set_error(error).unwrap_err(),
            ScenarioFailureConstructionError::NonCanonicalObservationInventory
        );
    }
}

#[test]
fn observation_failure_rejects_evaluation_non_mismatches() {
    let observation = observation_id("observation");
    let reference = observation_id("reference");
    for source in [
        ObservationEvaluationError::UnitMismatch {
            expected: ObservationUnit::Count,
            actual: ObservationUnit::Count,
        },
        ObservationEvaluationError::ValueKindMismatch {
            expected: ObservationValueKind::U64,
            actual: ObservationValueKind::U64,
        },
        ObservationEvaluationError::RelationalUnitMismatch {
            reference_id: reference.clone(),
            observed: ObservationUnit::Count,
            reference: ObservationUnit::Count,
        },
        ObservationEvaluationError::RelationalValueKindMismatch {
            reference_id: reference.clone(),
            observed: ObservationValueKind::U64,
            reference: ObservationValueKind::U64,
        },
        ObservationEvaluationError::RelationalUnitMismatch {
            reference_id: observation.clone(),
            observed: ObservationUnit::Count,
            reference: ObservationUnit::Frames,
        },
    ] {
        assert_eq!(
            ScenarioFailure::from_observation_set_error(ObservationSetError::InvalidObservation {
                id: observation.clone(),
                source,
            },)
            .unwrap_err(),
            ScenarioFailureConstructionError::ContradictoryObservationSetError
        );
    }
}

#[test]
fn observation_failure_rejects_equal_authority_digests() {
    let digest = EvidenceDigest::from_bytes(b"same");
    let error = ObservationSetError::UnboundAuthority {
        id: observation_id("projection"),
        source: AuthorityBindingError::ArtifactDigestMismatch {
            artifact_id: ScenarioArtifactId::parse("projection").unwrap(),
            expected: digest.clone(),
            actual: digest,
        },
    };

    assert_eq!(
        ScenarioFailure::from_observation_set_error(error).unwrap_err(),
        ScenarioFailureConstructionError::ContradictoryObservationSetError
    );
}

#[test]
fn observation_failure_rejects_contradictory_relational_payloads() {
    let dependent = observation_id("dependent");
    let reference = observation_id("reference");
    for error in [
        ObservationSetError::RelationalContractMissing {
            observation_id: dependent.clone(),
            reference_id: dependent.clone(),
        },
        ObservationSetError::RelationalContractUnitMismatch {
            observation_id: dependent.clone(),
            reference_id: reference.clone(),
            observed: ObservationUnit::Count,
            reference: ObservationUnit::Count,
        },
        ObservationSetError::RelationalContractUnitMismatch {
            observation_id: dependent.clone(),
            reference_id: dependent.clone(),
            observed: ObservationUnit::Count,
            reference: ObservationUnit::Frames,
        },
        ObservationSetError::RelationalContractValueKindMismatch {
            observation_id: dependent.clone(),
            reference_id: reference.clone(),
            observed: ObservationValueKind::U64,
            reference: ObservationValueKind::U64,
        },
        ObservationSetError::RelationalContractValueKindMismatch {
            observation_id: dependent.clone(),
            reference_id: dependent.clone(),
            observed: ObservationValueKind::U64,
            reference: ObservationValueKind::I64,
        },
        ObservationSetError::RelationalRequirementMismatch {
            observation_id: dependent.clone(),
            reference_id: dependent.clone(),
        },
        ObservationSetError::RelationalObservationMissing {
            observation_id: dependent.clone(),
            reference_id: dependent.clone(),
        },
    ] {
        assert_eq!(
            ScenarioFailure::from_observation_set_error(error).unwrap_err(),
            ScenarioFailureConstructionError::ContradictoryObservationSetError
        );
    }
}

#[test]
fn observation_failure_requires_canonical_relational_cycles() {
    let alpha = observation_id("alpha");
    let beta = observation_id("beta");
    for observation_ids in [
        vec![alpha.clone()],
        vec![alpha.clone(), alpha.clone()],
        vec![beta.clone(), alpha.clone()],
    ] {
        assert_eq!(
            ScenarioFailure::from_observation_set_error(ObservationSetError::RelationalCycle { observation_ids },)
                .unwrap_err(),
            ScenarioFailureConstructionError::InvalidRelationalCycle
        );
    }
}

#[test]
fn observation_failure_accepts_internally_consistent_public_errors() {
    assert!(
        ScenarioFailure::from_observation_set_error(ObservationSetError::DuplicateContractIds(vec![observation_id(
            "duplicate"
        )]),)
        .is_ok()
    );
    assert!(
        ScenarioFailure::from_observation_set_error(ObservationSetError::InvalidObservation {
            id: observation_id("value"),
            source: ObservationEvaluationError::UnitMismatch {
                expected: ObservationUnit::Count,
                actual: ObservationUnit::Frames,
            },
        },)
        .is_ok()
    );
    assert!(
        ScenarioFailure::from_observation_set_error(ObservationSetError::RelationalCycle {
            observation_ids: vec![observation_id("alpha"), observation_id("beta")],
        })
        .is_ok()
    );
}

#[test]
fn capability_and_process_failures_reject_nonfailures() {
    assert_eq!(
        ScenarioFailure::capability(available_gpu_decision()).unwrap_err(),
        ScenarioFailureConstructionError::AvailableCapability
    );
    assert_eq!(
        ScenarioFailure::process_timeout("runtime", Duration::ZERO).unwrap_err(),
        ScenarioFailureConstructionError::ZeroProcessTimeout
    );
    assert_eq!(
        ScenarioFailure::process_timeout("", Duration::from_secs(1)).unwrap_err(),
        ScenarioFailureConstructionError::EmptyProcessName
    );
}

#[cfg(unix)]
#[test]
fn successful_exit_status_cannot_become_a_process_failure() {
    use std::os::unix::process::ExitStatusExt as _;

    assert_eq!(
        ScenarioFailure::process_exited("runtime", std::process::ExitStatus::from_raw(0)).unwrap_err(),
        ScenarioFailureConstructionError::SuccessfulProcessExit
    );
}

#[cfg(unix)]
#[test]
fn process_failure_captures_a_portable_terminal_before_transport() {
    use std::os::unix::process::ExitStatusExt as _;

    let code = ScenarioFailure::process_exited("runtime", std::process::ExitStatus::from_raw(23 << 8)).unwrap();
    let signal = ScenarioFailure::process_exited("runtime", std::process::ExitStatus::from_raw(9)).unwrap();

    assert!(matches!(
        code.view(),
        ScenarioFailureView::Process {
            outcome: ProcessFailureOutcomeView::Exited(ProcessExitTerminal::Code(23)),
            ..
        }
    ));
    assert!(matches!(
        signal.view(),
        ScenarioFailureView::Process {
            outcome: ProcessFailureOutcomeView::Exited(ProcessExitTerminal::Signal(9)),
            ..
        }
    ));
    assert_eq!(ProcessExitTerminal::Code(23).to_string(), "exit code 23");
    assert_eq!(ProcessExitTerminal::Signal(9).to_string(), "signal 9");
}

#[test]
fn artifact_digest_failure_requires_distinct_structured_digests() {
    let digest = EvidenceDigest::from_bytes(b"same");
    assert_eq!(
        ScenarioFailure::artifact_digest_mismatch(
            ScenarioArtifactId::parse("projection").unwrap(),
            digest.clone(),
            digest,
        )
        .unwrap_err(),
        ScenarioFailureConstructionError::EqualArtifactDigests
    );
}

#[test]
fn negative_control_failure_rejects_caught_and_preserves_nonpassing_outcomes() {
    let control_id = NegativeControlId::parse("control.failure-ledger").unwrap();
    let mutation_id = MutationId::parse("mutation.failure-ledger").unwrap();
    assert_eq!(
        ScenarioFailure::negative_control(control_id.clone(), mutation_id.clone(), MutationOutcome::Caught,)
            .unwrap_err(),
        ScenarioFailureConstructionError::CaughtNegativeControl
    );

    for outcome in [
        MutationOutcome::Survived,
        MutationOutcome::Timeout,
        MutationOutcome::Unviable,
    ] {
        let failure = ScenarioFailure::negative_control(control_id.clone(), mutation_id.clone(), outcome).unwrap();
        assert_eq!(failure.category(), ScenarioFailureCategory::NegativeControl);
        let ScenarioFailureView::NegativeControl(control) = failure.view() else {
            panic!("negative-control failure changed view");
        };
        assert_eq!(control.control_id(), &control_id);
        assert_eq!(control.mutation_id(), &mutation_id);
        assert_eq!(control.outcome(), outcome);
    }
}

#[test]
fn teardown_and_harness_failures_preserve_typed_identity() {
    let expected = ScenarioTeardownFailure {
        phase: ScenarioTeardownPhase::CloseAdapters,
        resource: "gpu-readback".to_owned(),
        message: "close failed".to_owned(),
    };
    let teardown = ScenarioFailure::teardown(expected.clone()).unwrap();
    let ScenarioFailureView::Teardown(failure) = teardown.view() else {
        panic!("teardown failure changed view");
    };
    assert_eq!(failure, &expected);

    assert_eq!(
        ScenarioFailure::teardown(ScenarioTeardownFailure {
            phase: ScenarioTeardownPhase::CloseAdapters,
            resource: String::new(),
            message: "failed".to_owned(),
        })
        .unwrap_err(),
        ScenarioFailureConstructionError::EmptyTeardownFailure
    );
    assert_eq!(
        ScenarioFailure::teardown(ScenarioTeardownFailure {
            phase: ScenarioTeardownPhase::CloseAdapters,
            resource: "gpu-readback".to_owned(),
            message: String::new(),
        })
        .unwrap_err(),
        ScenarioFailureConstructionError::EmptyTeardownFailure
    );

    let harness = ScenarioFailure::harness_contract(
        HarnessContractCode::parse("events.finish-without-start").unwrap(),
        "finish event had no matching start",
    )
    .unwrap();
    assert_eq!(harness.category(), ScenarioFailureCategory::HarnessContract);
    assert!(harness.to_string().contains("events.finish-without-start"));
}
