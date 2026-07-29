use std::{num::NonZeroUsize, path::PathBuf, time::Duration};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioId, MutationOutcome, OracleId,
};

use crate::{
    contract::{ScenarioEvidencePolicy, ScenarioNegativeControlBinding},
    AutomationMode, CapabilityExecutionDecision, CapabilityPreflightStatus, ClockControl,
    FixedTimestep, InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    RandomnessControl, ScenarioAdapter, ScenarioCapability, ScenarioReviewStatus,
};

use super::{
    model_tests::{
        available_gpu_execution_decision, failed_gpu_execution_decision,
        unavailable_gpu_execution_decision,
    },
    outcome::{ScenarioOutcome, ScenarioOutcomeEvidence, ScenarioOutcomeEvidenceError},
    outcome_tests::{
        authority, completed, control, controlled_policy, derive, execution_id, metadata,
        negative_control_evidence, observation_contract, observation_id, policy, typed_observation,
    },
    ExpectedValueAuthority, HarnessContractCode, ObservationContract, ObservationExpectation,
    ObservationId, ObservationRequirement, ObservationSetContract, ObservationUnit,
    ObservationValue, ObservedObservation, ScenarioArtifactSet, ScenarioFailure,
    ScenarioFailureCategory, ScenarioFailureView, ScenarioHookErrorKind, ScenarioHookPhase,
    ScenarioSkip, ScenarioStepKind, ScenarioStepPhase, ScenarioTeardownEvidence,
    ScenarioTeardownNotStartedKind, TypedObservation,
};

const WORKSPACE_ROOT: &str = "/tmp/acacia-outcome-evidence";

fn runtime_skip(reason: &str) -> ScenarioSkip {
    ScenarioSkip::runtime_step(
        ScenarioStepPhase::Scenario,
        ScenarioStepKind::Then,
        NonZeroUsize::new(9).unwrap(),
        "the result is observed",
        reason,
    )
    .unwrap()
}

fn harness_failure() -> ScenarioFailure {
    ScenarioFailure::harness_contract(
        HarnessContractCode::parse("outcome.terminal-fixture").unwrap(),
        "terminal fixture could not start",
    )
    .unwrap()
}

fn assert_not_started_terminal(
    evidence: &ScenarioOutcomeEvidence,
    outcome: ScenarioOutcome,
    kind: ScenarioTeardownNotStartedKind,
    capability_count: usize,
    failure_count: usize,
) {
    assert_eq!(evidence.outcome(), outcome);
    assert_eq!(evidence.attempt(), 0);
    assert_eq!(evidence.duration(), Duration::ZERO);
    assert!(evidence.installed_adapters().is_empty());
    assert_eq!(evidence.capability_decisions().len(), capability_count);
    assert!(evidence.observations().is_empty());
    assert_eq!(evidence.artifacts().artifacts().len(), 0);
    assert!(evidence.negative_controls().is_empty());
    assert_eq!(evidence.failures().len(), failure_count);
    assert!(evidence.skips().is_empty());
    assert!(evidence.teardown().completed_report().is_none());
    assert!(!evidence.teardown().is_success());
    match evidence.teardown() {
        ScenarioTeardownEvidence::NotStarted(teardown) => {
            assert_eq!(teardown.kind(), kind);
            assert_eq!(
                teardown.capability_decisions(),
                evidence.capability_decisions()
            );
        }
        ScenarioTeardownEvidence::Completed(_) => {
            panic!("a zero-attempt terminal cannot claim completed teardown")
        }
    }
}

fn foreign_observation() -> TypedObservation {
    let id = ObservationId::parse("foreign.result").unwrap();
    let contract = ObservationContract::new(
        id.clone(),
        ObservationRequirement::Required,
        ObservationUnit::Unitless,
        ObservationExpectation::Exact(ObservationValue::Bool(true)),
        ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(
            b"foreign outcome authority",
        )),
    )
    .unwrap();
    let foreign_policy = ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.foreign-outcome").unwrap(),
        OracleId::parse("oracle.foreign-outcome").unwrap(),
        vec![id.clone()],
        ObservationSetContract::new(vec![contract]).unwrap(),
        Vec::new(),
    )
    .unwrap();
    foreign_policy
        .observation_contract()
        .finalize(
            vec![ObservedObservation::new(
                id,
                ObservationUnit::Unitless,
                ObservationValue::Bool(true),
            )],
            &ScenarioArtifactSet::default(),
        )
        .unwrap()
        .observations()[0]
        .clone()
}

fn foreign_control_policy() -> ScenarioEvidencePolicy {
    ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.foreign-outcome-evidence").unwrap(),
        OracleId::parse("oracle.outcome-evidence").unwrap(),
        vec![observation_id()],
        ObservationSetContract::new(vec![observation_contract(true)]).unwrap(),
        vec![ScenarioNegativeControlBinding::new(
            control(),
            observation_id(),
        )],
    )
    .unwrap()
}

#[test]
fn outcome_vocabulary_is_closed_and_stable() {
    assert_eq!(
        ScenarioOutcome::ALL,
        [
            ScenarioOutcome::Passed,
            ScenarioOutcome::Failed,
            ScenarioOutcome::Unavailable,
            ScenarioOutcome::Skipped,
            ScenarioOutcome::Disputed,
        ]
    );
    assert_eq!(
        ScenarioOutcome::ALL.map(ScenarioOutcome::as_str),
        ["passed", "failed", "unavailable", "skipped", "disputed"]
    );
}

#[test]
fn duplicate_skip_identity_cannot_be_hidden_by_changing_the_reason() {
    let policy = policy();
    let mut evidence = completed(Vec::new());
    evidence
        .skips
        .extend([runtime_skip("blocked first"), runtime_skip("blocked later")]);

    assert_eq!(
        derive(
            &metadata(),
            &policy,
            ScenarioReviewStatus::Approved,
            evidence,
        )
        .unwrap_err(),
        ScenarioOutcomeEvidenceError::DuplicateSkip {
            source_line: NonZeroUsize::new(9).unwrap(),
            text: "the result is observed".to_owned(),
        }
    );
}

#[test]
fn failures_and_surviving_controls_take_precedence_over_skip() {
    let policy = policy();
    let mut failed = completed(Vec::new());
    failed.skips.push(runtime_skip("setup failed"));
    failed.failures.push(harness_failure());
    let failed = derive(&metadata(), &policy, ScenarioReviewStatus::Approved, failed).unwrap();
    assert_eq!(failed.outcome(), ScenarioOutcome::Failed);
    assert!(failed
        .failures()
        .iter()
        .any(|failure| failure.category() == ScenarioFailureCategory::HarnessContract));

    let controlled_policy = controlled_policy();
    let mut control_survived = completed(Vec::new());
    control_survived
        .skips
        .push(runtime_skip("control run blocked a later step"));
    control_survived
        .negative_controls
        .push(negative_control_evidence(
            &controlled_policy,
            MutationOutcome::Survived,
        ));
    let control_survived = derive(
        &metadata(),
        &controlled_policy,
        ScenarioReviewStatus::Approved,
        control_survived,
    )
    .unwrap();
    assert_eq!(control_survived.outcome(), ScenarioOutcome::Failed);
    assert!(control_survived
        .failures()
        .iter()
        .any(|failure| failure.category() == ScenarioFailureCategory::NegativeControl));
}

#[test]
fn adapter_root_clock_seed_and_declaration_are_observed_not_substitutable() {
    let policy = policy();
    let mut controlled_metadata = metadata();
    controlled_metadata
        .adapters
        .insert(ScenarioAdapter::RuntimePlay);
    controlled_metadata.clock = ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap());
    controlled_metadata.randomness = RandomnessControl::Seed(41);
    let exact_clock = InstalledClockControl::FixedSeconds {
        seconds_bits: (1.0_f32 / 60.0).to_bits(),
    };

    let substitutions = [
        (
            "workspace root",
            InstalledAdapterReport::observed_for_test(
                ScenarioAdapter::RuntimePlay,
                PathBuf::from("/tmp/substituted-root"),
                exact_clock,
                InstalledRandomnessControl::Seed(41),
            ),
        ),
        (
            "clock",
            InstalledAdapterReport::observed_for_test(
                ScenarioAdapter::RuntimePlay,
                PathBuf::from(WORKSPACE_ROOT),
                InstalledClockControl::Wall,
                InstalledRandomnessControl::Seed(41),
            ),
        ),
        (
            "random seed",
            InstalledAdapterReport::observed_for_test(
                ScenarioAdapter::RuntimePlay,
                PathBuf::from(WORKSPACE_ROOT),
                exact_clock,
                InstalledRandomnessControl::Seed(99),
            ),
        ),
    ];
    for (name, report) in substitutions {
        let mut evidence = completed(vec![typed_observation(&policy, true)]);
        evidence.installed_adapters.push(report);
        let outcome = derive(
            &controlled_metadata,
            &policy,
            ScenarioReviewStatus::Approved,
            evidence,
        )
        .unwrap();
        assert_eq!(outcome.outcome(), ScenarioOutcome::Failed, "{name}");
        assert!(
            outcome
                .failures()
                .iter()
                .any(|failure| failure.category() == ScenarioFailureCategory::Adapter),
            "{name}"
        );
    }

    let mut undeclared = completed(vec![typed_observation(&policy, true)]);
    undeclared
        .installed_adapters
        .push(InstalledAdapterReport::observed_for_test(
            ScenarioAdapter::RuntimePlay,
            PathBuf::from(WORKSPACE_ROOT),
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        ));
    let undeclared = derive(
        &metadata(),
        &policy,
        ScenarioReviewStatus::Approved,
        undeclared,
    )
    .unwrap();
    assert_eq!(undeclared.outcome(), ScenarioOutcome::Failed);
    assert!(undeclared
        .failures()
        .iter()
        .any(|failure| failure.category() == ScenarioFailureCategory::Adapter));
}

#[test]
fn controls_without_an_adapter_are_exact_red_evidence_not_a_panic() {
    let policy = policy();
    let mut controlled_metadata = metadata();
    controlled_metadata.clock = ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap());
    controlled_metadata.randomness = RandomnessControl::Seed(41);

    let evidence = derive(
        &controlled_metadata,
        &policy,
        ScenarioReviewStatus::Approved,
        completed(vec![typed_observation(&policy, true)]),
    )
    .unwrap();

    assert_eq!(evidence.outcome(), ScenarioOutcome::Failed);
    assert!(evidence.installed_adapters().is_empty());
    let contract_codes = evidence
        .failures()
        .iter()
        .filter_map(|failure| match failure.view() {
            ScenarioFailureView::HarnessContract { code, .. } => Some(code.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        contract_codes,
        [
            "outcome.clock-control-without-adapter",
            "outcome.randomness-control-without-adapter",
        ]
    );
}

#[test]
fn duplicate_and_foreign_observations_become_inventory_failures() {
    let policy = policy();
    let matching = typed_observation(&policy, true);
    let cases = [
        ("duplicate", vec![matching.clone(), matching]),
        ("foreign", vec![foreign_observation()]),
    ];

    for (name, observations) in cases {
        let outcome = derive(
            &metadata(),
            &policy,
            ScenarioReviewStatus::Approved,
            completed(observations),
        )
        .unwrap();
        assert_eq!(outcome.outcome(), ScenarioOutcome::Failed, "{name}");
        assert!(outcome.observations().is_empty(), "{name}");
        assert!(
            outcome.failures().iter().any(|failure| {
                failure.category() == ScenarioFailureCategory::ObservationInventory
            }),
            "{name}"
        );
    }
}

#[test]
fn duplicate_and_foreign_policy_negative_controls_are_rejected() {
    let policy = controlled_policy();
    let caught = negative_control_evidence(&policy, MutationOutcome::Caught);
    let mut duplicate = completed(vec![typed_observation(&policy, true)]);
    duplicate.negative_controls.extend([caught.clone(), caught]);
    assert_eq!(
        derive(
            &metadata(),
            &policy,
            ScenarioReviewStatus::Approved,
            duplicate,
        )
        .unwrap_err(),
        ScenarioOutcomeEvidenceError::DuplicateNegativeControl(control().id)
    );

    let foreign_policy = foreign_control_policy();
    let mut foreign = completed(vec![typed_observation(&policy, true)]);
    foreign.negative_controls.push(negative_control_evidence(
        &foreign_policy,
        MutationOutcome::Caught,
    ));
    assert_eq!(
        derive(
            &metadata(),
            &policy,
            ScenarioReviewStatus::Approved,
            foreign,
        )
        .unwrap_err(),
        ScenarioOutcomeEvidenceError::NegativeControlBindingMismatch(control().id)
    );

    let replayed = negative_control_evidence(&policy, MutationOutcome::Caught);
    let mut foreign_execution = metadata();
    foreign_execution.scenario_id =
        GherkinScenarioId::parse("outcome-evidence-control-replay-001").unwrap();
    let mut replay = completed(vec![typed_observation(&policy, true)]);
    replay.capability_decision =
        CapabilityExecutionDecision::for_test(execution_id(&foreign_execution), Vec::new());
    replay.negative_controls.push(replayed);
    assert_eq!(
        derive(
            &foreign_execution,
            &policy,
            ScenarioReviewStatus::Approved,
            replay,
        )
        .unwrap_err(),
        ScenarioOutcomeEvidenceError::NegativeControlBindingMismatch(control().id)
    );
}

#[test]
fn completed_capability_decision_must_match_execution_status_and_inventory() {
    let policy = policy();
    let mut gpu_metadata = metadata();
    gpu_metadata.capabilities.insert(ScenarioCapability::Gpu);

    let missing = completed(vec![typed_observation(&policy, true)]);
    assert_eq!(
        derive(
            &gpu_metadata,
            &policy,
            ScenarioReviewStatus::Approved,
            missing,
        )
        .unwrap_err(),
        ScenarioOutcomeEvidenceError::InvalidCapabilityInventory {
            missing: vec![ScenarioCapability::Gpu],
            unexpected: Vec::new(),
        }
    );

    let no_capability_metadata = metadata();
    let mut unexpected = completed(vec![typed_observation(&policy, true)]);
    unexpected.capability_decision =
        available_gpu_execution_decision(execution_id(&no_capability_metadata));
    assert_eq!(
        derive(
            &no_capability_metadata,
            &policy,
            ScenarioReviewStatus::Approved,
            unexpected,
        )
        .unwrap_err(),
        ScenarioOutcomeEvidenceError::InvalidCapabilityInventory {
            missing: Vec::new(),
            unexpected: vec![ScenarioCapability::Gpu],
        }
    );

    let available = available_gpu_execution_decision(execution_id(&gpu_metadata));
    let repeated_outcome = available.outcomes()[0].clone();
    let mut duplicate = completed(vec![typed_observation(&policy, true)]);
    duplicate.capability_decision = CapabilityExecutionDecision::for_test(
        execution_id(&gpu_metadata),
        vec![repeated_outcome.clone(), repeated_outcome],
    );
    assert_eq!(
        derive(
            &gpu_metadata,
            &policy,
            ScenarioReviewStatus::Approved,
            duplicate,
        )
        .unwrap_err(),
        ScenarioOutcomeEvidenceError::DuplicateCapability(ScenarioCapability::Gpu)
    );

    let unavailable = unavailable_gpu_execution_decision(execution_id(&gpu_metadata));
    let failed = failed_gpu_execution_decision(execution_id(&gpu_metadata));
    for (actual_status, decision) in [
        (CapabilityPreflightStatus::Unavailable, unavailable),
        (CapabilityPreflightStatus::Failed, failed),
    ] {
        let mut non_available = completed(vec![typed_observation(&policy, true)]);
        non_available.capability_decision = decision;
        assert_eq!(
            derive(
                &gpu_metadata,
                &policy,
                ScenarioReviewStatus::Approved,
                non_available,
            )
            .unwrap_err(),
            ScenarioOutcomeEvidenceError::CapabilityStatusMismatch {
                expected: CapabilityPreflightStatus::Available,
                actual: actual_status,
            }
        );
    }

    let mut foreign_metadata = gpu_metadata.clone();
    foreign_metadata.scenario_id =
        GherkinScenarioId::parse("outcome-evidence-foreign-completion-001").unwrap();
    let mut foreign = completed(vec![typed_observation(&policy, true)]);
    foreign.capability_decision = available_gpu_execution_decision(execution_id(&foreign_metadata));
    assert!(matches!(
        derive(
            &gpu_metadata,
            &policy,
            ScenarioReviewStatus::Approved,
            foreign,
        ),
        Err(ScenarioOutcomeEvidenceError::CapabilityExecutionIdentityMismatch { .. })
    ));
}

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

    let no_capability_metadata = super::outcome_tests::metadata();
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
