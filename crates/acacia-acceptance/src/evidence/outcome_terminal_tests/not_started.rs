use super::*;

#[test]
fn every_not_started_terminal_has_an_exact_empty_execution_payload() {
    let mut metadata = metadata();
    metadata.capabilities.insert(ScenarioCapability::Gpu);
    let policy = policy();
    let approved = authority(&metadata, &policy, ScenarioReviewStatus::Approved);

    let unavailable_decision = unavailable_gpu_execution_decision(approved.execution_id().clone());
    let unavailable =
        ScenarioOutcomeEvidence::capability_unavailable(&approved, &unavailable_decision).unwrap();
    assert_not_started_terminal(
        &unavailable,
        ScenarioOutcome::Unavailable,
        ScenarioTeardownNotStartedKind::CapabilityUnavailable,
        1,
        0,
    );

    let failed_decision = failed_gpu_execution_decision(approved.execution_id().clone());
    let failed = ScenarioOutcomeEvidence::capability_failed(&approved, &failed_decision).unwrap();
    assert_not_started_terminal(
        &failed,
        ScenarioOutcome::Failed,
        ScenarioTeardownNotStartedKind::CapabilityFailed,
        1,
        0,
    );

    let disputed_authority = authority(&metadata, &policy, ScenarioReviewStatus::Disputed);
    let disputed = ScenarioOutcomeEvidence::disputed(&disputed_authority).unwrap();
    assert_not_started_terminal(
        &disputed,
        ScenarioOutcome::Disputed,
        ScenarioTeardownNotStartedKind::Disputed,
        0,
        0,
    );

    let available_decision = available_gpu_execution_decision(approved.execution_id().clone());
    let harness = ScenarioOutcomeEvidence::harness_failed(
        &approved,
        &available_decision,
        vec![harness_failure()],
    )
    .unwrap();
    assert_not_started_terminal(
        &harness,
        ScenarioOutcome::Failed,
        ScenarioTeardownNotStartedKind::HarnessFailed,
        1,
        1,
    );
    assert_eq!(
        harness.failures()[0].category(),
        ScenarioFailureCategory::HarnessContract
    );
}

#[test]
fn terminal_authority_and_harness_failure_inputs_are_sealed() {
    let mut metadata = metadata();
    metadata.capabilities.insert(ScenarioCapability::Gpu);
    let policy = policy();
    let approved = authority(&metadata, &policy, ScenarioReviewStatus::Approved);

    let unavailable_decision = unavailable_gpu_execution_decision(approved.execution_id().clone());
    assert!(matches!(
        ScenarioOutcomeEvidence::harness_failed(
            &approved,
            &unavailable_decision,
            vec![harness_failure()],
        ),
        Err(ScenarioOutcomeEvidenceError::CapabilityStatusMismatch { .. })
    ));

    let available_decision = available_gpu_execution_decision(approved.execution_id().clone());
    let non_harness =
        ScenarioFailure::observation_mismatch(typed_observation(&policy, false)).unwrap();
    assert_eq!(
        ScenarioOutcomeEvidence::harness_failed(&approved, &available_decision, vec![non_harness])
            .unwrap_err(),
        ScenarioOutcomeEvidenceError::MissingHarnessContract
    );

    let mut foreign_metadata = metadata.clone();
    foreign_metadata.scenario_id =
        GherkinScenarioId::parse("outcome-evidence-foreign-001").unwrap();
    let foreign_decision = available_gpu_execution_decision(execution_id(&foreign_metadata));
    assert!(matches!(
        ScenarioOutcomeEvidence::harness_failed(
            &approved,
            &foreign_decision,
            vec![harness_failure()],
        ),
        Err(ScenarioOutcomeEvidenceError::CapabilityExecutionIdentityMismatch { .. })
    ));

    let no_capability_metadata = super::super::outcome_tests::metadata();
    let no_capability_authority = authority(
        &no_capability_metadata,
        &policy,
        ScenarioReviewStatus::Approved,
    );
    let unexpected_gpu =
        available_gpu_execution_decision(no_capability_authority.execution_id().clone());
    assert_eq!(
        ScenarioOutcomeEvidence::harness_failed(
            &no_capability_authority,
            &unexpected_gpu,
            vec![harness_failure()],
        )
        .unwrap_err(),
        ScenarioOutcomeEvidenceError::InvalidCapabilityInventory {
            missing: Vec::new(),
            unexpected: vec![ScenarioCapability::Gpu],
        }
    );

    let disputed = authority(&metadata, &policy, ScenarioReviewStatus::Disputed);
    let disputed_decision = available_gpu_execution_decision(disputed.execution_id().clone());
    assert!(matches!(
        ScenarioOutcomeEvidence::harness_failed(
            &disputed,
            &disputed_decision,
            vec![harness_failure()],
        ),
        Err(ScenarioOutcomeEvidenceError::ReviewStatusMismatch { .. })
    ));
    let disputed_unavailable = unavailable_gpu_execution_decision(disputed.execution_id().clone());
    assert!(matches!(
        ScenarioOutcomeEvidence::capability_unavailable(&disputed, &disputed_unavailable),
        Err(ScenarioOutcomeEvidenceError::ReviewStatusMismatch { .. })
    ));

    let mut manual_metadata = metadata;
    manual_metadata.automation = AutomationMode::Manual;
    let manual = authority(&manual_metadata, &policy, ScenarioReviewStatus::Approved);
    let manual_available = available_gpu_execution_decision(manual.execution_id().clone());
    assert_eq!(
        ScenarioOutcomeEvidence::harness_failed(
            &manual,
            &manual_available,
            vec![harness_failure()],
        )
        .unwrap_err(),
        ScenarioOutcomeEvidenceError::ManualScenario
    );
    let manual_unavailable = unavailable_gpu_execution_decision(manual.execution_id().clone());
    assert_eq!(
        ScenarioOutcomeEvidence::capability_unavailable(&manual, &manual_unavailable).unwrap_err(),
        ScenarioOutcomeEvidenceError::ManualScenario
    );
}

#[test]
fn not_started_harness_failure_preserves_structured_event_failures() {
    let mut metadata = metadata();
    metadata.capabilities.insert(ScenarioCapability::Gpu);
    let approved = authority(&metadata, &policy(), ScenarioReviewStatus::Approved);
    let available_decision = available_gpu_execution_decision(approved.execution_id().clone());
    let hook = ScenarioFailure::hook(
        ScenarioHookPhase::Before,
        ScenarioHookErrorKind::Panic,
        "before hook panicked",
    )
    .unwrap();

    let evidence = ScenarioOutcomeEvidence::harness_failed(
        &approved,
        &available_decision,
        vec![hook, harness_failure()],
    )
    .unwrap();

    assert_eq!(evidence.failures().len(), 2);
    assert_eq!(
        evidence.failures()[0].category(),
        ScenarioFailureCategory::Hook
    );
    assert_eq!(
        evidence.failures()[1].category(),
        ScenarioFailureCategory::HarnessContract
    );
}
