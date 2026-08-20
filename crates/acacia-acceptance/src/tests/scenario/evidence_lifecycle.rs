use std::num::NonZeroUsize;

use acacia_validation::EvidenceDigest;

use super::*;
use crate::{
    ArtifactLogicalPath, ArtifactMediaType, CapabilityExecutionDecision, HarnessContractCode,
    ObservationId, ObservationUnit, ObservationValue, ObservedObservation, ScenarioArtifact,
    ScenarioArtifactId, ScenarioFailure, ScenarioSkip, ScenarioStepKind, ScenarioStepPhase,
};

#[test]
fn scenario_plan_rejects_a_foreign_capability_decision() {
    let metadata = metadata();
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let foreign_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("runtime-foreign-capability-001").unwrap(),
    );
    let decision = CapabilityExecutionDecision::for_test(foreign_id.clone(), Vec::new());
    let (scope, _) = installed_scope("falling_body");
    let fixture = scope.plan().fixture().clone();
    drop(scope);
    let authority = test_evidence_authority(execution_id.clone(), metadata.clone());

    let error = ScenarioPlan::new(
        execution_id,
        metadata,
        authority,
        Some(fixture),
        decision,
        ScenarioCompletionSink::from_recorder(|_, _, _| Ok(())),
    )
    .unwrap_err();

    assert!(error.contains(&foreign_id.to_string()), "{error}");
    assert!(error.contains("capability decision identity"), "{error}");
}

#[test]
fn completion_retains_pre_cleanup_evidence_and_then_removes_the_workspace() {
    let (mut scope, recorded) = installed_scope("falling_body");
    let scenario_root = install_planned_workspace(&mut scope);
    let working_root = scope.fixture().unwrap().working_root().to_owned();
    let execution_id = scope.plan().execution_id().clone();
    let observation = ObservedObservation::new(
        ObservationId::parse("snapshot.frame").unwrap(),
        ObservationUnit::Frames,
        ObservationValue::U64(5),
    );
    scope.record_observation(observation.clone()).unwrap();
    let artifact = ScenarioArtifact::from_bytes(
        ScenarioArtifactId::parse("snapshot.world").unwrap(),
        ArtifactLogicalPath::parse("snapshots/world.acacia").unwrap(),
        ArtifactMediaType::parse("application/octet-stream").unwrap(),
        b"captured before teardown",
    );
    let artifact_digest = artifact.digest().clone();
    scope.record_artifact(artifact).unwrap();
    let failure = ScenarioFailure::harness_contract(
        HarnessContractCode::parse("scenario.controlled-failure").unwrap(),
        "controlled lifecycle evidence",
    )
    .unwrap();
    scope.record_failure(failure.clone()).unwrap();
    let skip = ScenarioSkip::runtime_step(
        ScenarioStepPhase::Scenario,
        ScenarioStepKind::Then,
        NonZeroUsize::new(9).unwrap(),
        "the optional result is observed",
        "the reviewed optional subsystem is disabled",
    )
    .unwrap();
    scope.record_skip(skip.clone()).unwrap();

    let report = scope.complete().unwrap();

    assert!(report.is_success(), "{report}");
    assert!(!scenario_root.exists());
    let records = recorded.borrow();
    assert_eq!(records.len(), 1);
    let (draft, recorded_report) = &records[0];
    assert_eq!(recorded_report, &report);
    assert_eq!(
        draft.workspace_root.as_deref(),
        Some(working_root.as_path())
    );
    assert_eq!(
        draft.capability_decision.execution_id(),
        &execution_id,
        "the consumed decision remains bound to the completed execution"
    );
    assert_eq!(draft.installed_adapters.len(), 1);
    assert_eq!(draft.observations, [observation]);
    assert_eq!(
        draft
            .artifacts
            .get(&ScenarioArtifactId::parse("snapshot.world").unwrap())
            .unwrap()
            .digest(),
        &artifact_digest
    );
    assert_eq!(draft.failures, [failure]);
    assert_eq!(draft.skips, [skip]);
    assert!(draft.negative_controls.is_empty());
    let _captured_duration = draft.duration;
}

#[test]
fn duplicate_artifact_is_rejected_without_erasing_the_first_capture() {
    let (mut scope, recorded) = installed_scope("falling_body");
    install_planned_workspace(&mut scope);
    let id = ScenarioArtifactId::parse("snapshot.world").unwrap();
    let media_type = ArtifactMediaType::parse("application/octet-stream").unwrap();
    scope
        .record_artifact(ScenarioArtifact::from_bytes(
            id.clone(),
            ArtifactLogicalPath::parse("snapshots/first.acacia").unwrap(),
            media_type.clone(),
            b"first",
        ))
        .unwrap();
    let error = scope
        .record_artifact(ScenarioArtifact::from_bytes(
            id.clone(),
            ArtifactLogicalPath::parse("snapshots/second.acacia").unwrap(),
            media_type,
            b"second",
        ))
        .unwrap_err();

    assert!(error.contains("recorded more than once"), "{error}");
    scope.complete().unwrap();
    let records = recorded.borrow();
    let artifact = records[0].0.artifacts.get(&id).unwrap();
    assert_eq!(artifact.digest(), &EvidenceDigest::from_bytes(b"first"));
}

#[test]
fn evidence_recording_and_completion_are_closed_after_the_first_attempt() {
    let (mut scope, recorded) = installed_scope("falling_body");
    install_planned_workspace(&mut scope);

    scope.complete().unwrap();
    let completion_error = scope.complete().unwrap_err();
    let recording_error = scope
        .record_observation(ObservedObservation::new(
            ObservationId::parse("snapshot.frame").unwrap(),
            ObservationUnit::Frames,
            ObservationValue::U64(5),
        ))
        .unwrap_err();

    assert!(
        completion_error.contains("more than once"),
        "{completion_error}"
    );
    assert!(
        recording_error.contains("after completion began"),
        "{recording_error}"
    );
    assert_eq!(recorded.borrow().len(), 1);
}

#[test]
fn standalone_teardown_cannot_later_claim_a_normal_completion() {
    let (mut scope, recorded) = installed_scope("falling_body");
    let scenario_root = install_planned_workspace(&mut scope);

    assert!(scope.teardown().unwrap().is_success());
    let error = scope.complete().unwrap_err();

    assert!(
        error.contains("after standalone teardown"),
        "unexpected completion error: {error}"
    );
    assert!(!scenario_root.exists());
    assert!(recorded.borrow().is_empty());
}

#[test]
fn completion_draft_records_the_exact_artifact_bytes_not_a_live_path() {
    let (mut scope, recorded) = installed_scope("falling_body");
    install_planned_workspace(&mut scope);
    let bytes = b"immutable capture";
    scope
        .record_artifact(ScenarioArtifact::from_bytes(
            ScenarioArtifactId::parse("snapshot.bytes").unwrap(),
            ArtifactLogicalPath::parse("snapshots/bytes.bin").unwrap(),
            ArtifactMediaType::parse("application/octet-stream").unwrap(),
            bytes,
        ))
        .unwrap();

    scope.complete().unwrap();

    let records = recorded.borrow();
    let artifact = records[0]
        .0
        .artifacts
        .get(&ScenarioArtifactId::parse("snapshot.bytes").unwrap())
        .unwrap();
    assert_eq!(artifact.bytes(), bytes);
}
