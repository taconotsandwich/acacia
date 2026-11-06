use std::{num::NonZeroUsize, path::PathBuf, time::Duration};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioId, MutationOutcome, OracleId,
};

use crate::{
    AutomationMode, CapabilityExecutionDecision, CapabilityPreflightStatus, ClockControl,
    FixedTimestep, InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    RandomnessControl, ScenarioAdapter, ScenarioAdapterFailurePhase, ScenarioCapability,
    ScenarioReviewStatus,
    contract::{ScenarioEvidencePolicy, ScenarioNegativeControlBinding},
};

use super::{
    ExpectedValueAuthority, HarnessContractCode, ObservationContract, ObservationExpectation,
    ObservationId, ObservationRequirement, ObservationSetContract, ObservationUnit,
    ObservationValue, ObservedObservation, ScenarioArtifactSet, ScenarioFailure,
    ScenarioFailureCategory, ScenarioFailureView, ScenarioHookErrorKind, ScenarioHookPhase,
    ScenarioSkip, ScenarioStepKind, ScenarioStepPhase, ScenarioTeardownEvidence,
    ScenarioTeardownNotStartedKind, TypedObservation,
    model_tests::{
        available_gpu_execution_decision, failed_gpu_execution_decision,
        unavailable_gpu_execution_decision,
    },
    outcome::{ScenarioOutcome, ScenarioOutcomeEvidence, ScenarioOutcomeEvidenceError},
    outcome_tests::{
        authority, completed, control, controlled_policy, derive, execution_id, metadata,
        negative_control_evidence, observation_contract, observation_id, policy, typed_observation,
    },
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
    assert!(
        failed
            .failures()
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::HarnessContract)
    );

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
    assert!(
        control_survived
            .failures()
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::NegativeControl)
    );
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
                InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
                exact_clock,
                InstalledRandomnessControl::Seed(41),
            ),
        ),
        (
            "clock",
            InstalledAdapterReport::observed_for_test(
                ScenarioAdapter::RuntimePlay,
                PathBuf::from(WORKSPACE_ROOT),
                InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
                InstalledClockControl::Wall,
                InstalledRandomnessControl::Seed(41),
            ),
        ),
        (
            "random seed",
            InstalledAdapterReport::observed_for_test(
                ScenarioAdapter::RuntimePlay,
                PathBuf::from(WORKSPACE_ROOT),
                InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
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
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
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
    assert!(
        undeclared
            .failures()
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::Adapter)
    );
}

#[test]
fn independent_adapter_workspace_ownership_is_validated() {
    let policy = policy();
    let mut declared = metadata();
    declared.adapters.insert(ScenarioAdapter::RuntimePlay);

    let independent_report = |root| {
        InstalledAdapterReport::observed_for_test(
            ScenarioAdapter::RuntimePlay,
            PathBuf::from(root),
            InstalledAdapterReport::INDEPENDENT_FIXTURE_COPY,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    };
    let mut isolated = completed(vec![typed_observation(&policy, true)]);
    isolated
        .installed_adapters
        .push(independent_report("/tmp/acacia-independent-fixture"));
    let isolated = derive(&declared, &policy, ScenarioReviewStatus::Approved, isolated).unwrap();
    assert_eq!(isolated.outcome(), ScenarioOutcome::Passed);

    let mut false_isolation = completed(vec![typed_observation(&policy, true)]);
    false_isolation
        .installed_adapters
        .push(independent_report(WORKSPACE_ROOT));
    let false_isolation = derive(
        &declared,
        &policy,
        ScenarioReviewStatus::Approved,
        false_isolation,
    )
    .unwrap();
    assert_eq!(false_isolation.outcome(), ScenarioOutcome::Failed);
    assert!(false_isolation.failures().iter().any(|failure| matches!(
        failure.view(),
        ScenarioFailureView::Adapter {
            adapter: ScenarioAdapter::RuntimePlay,
            phase: ScenarioAdapterFailurePhase::Readback,
            diagnostic:
                "installed adapter claims an independent workspace but reported the scenario workspace root",
        }
    )));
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

mod not_started;
