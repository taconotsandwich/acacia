use std::{collections::BTreeSet, num::NonZeroUsize, path::PathBuf, time::Duration};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioId, MutationEvidence, MutationId,
    MutationOutcome, NegativeControl, NegativeControlId, OracleClass, OracleId, OracleIndependence,
    RequirementCriticality, RequirementId,
};

use crate::{
    AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, InstalledAdapterReport,
    InstalledClockControl, InstalledRandomnessControl, RandomnessControl, ScenarioAdapter,
    ScenarioCapability, ScenarioExecutionId, ScenarioMetadata, ScenarioReviewStatus,
    ScenarioTeardownPhase, ScenarioTeardownReport,
    contract::{ScenarioEvidenceAuthority, ScenarioEvidencePolicy, ScenarioNegativeControlBinding},
};

use super::{
    HarnessContractCode, ScenarioFailure, ScenarioFailureCategory, ScenarioSkip, ScenarioStepKind,
    ScenarioStepPhase,
    artifact::ScenarioArtifactSet,
    model_tests::{failed_gpu_execution_decision, unavailable_gpu_execution_decision},
    negative_control::{NegativeControlAttemptEvidence, NegativeControlEvidence},
    observation::{
        ExpectedValueAuthority, ObservationContract, ObservationExpectation, ObservationId,
        ObservationRequirement, ObservationSetContract, ObservationUnit, ObservationValue,
        ObservedObservation, TypedObservation,
    },
    outcome::{
        CompletedScenarioEvidence, CompletedScenarioEvidenceTestInput, ScenarioOutcome,
        ScenarioOutcomeEvidence, ScenarioOutcomeEvidenceError,
    },
};

const WORKSPACE_ROOT: &str = "/tmp/acacia-outcome-evidence";

pub(super) fn metadata() -> ScenarioMetadata {
    ScenarioMetadata {
        source_path: PathBuf::from("crates/acacia-acceptance/tests/features/outcome.feature"),
        source_line: 4,
        feature: "Outcome evidence".to_owned(),
        scenario: "Outcome evidence is derived".to_owned(),
        scenario_id: GherkinScenarioId::parse("outcome-evidence-001").unwrap(),
        cases: Vec::new(),
        requirement_id: RequirementId::parse("runtime.outcome.evidence").unwrap(),
        criticality: RequirementCriticality::Required,
        oracle_class: OracleClass::ReferenceModel,
        oracle_independence: OracleIndependence::IndependentlyDerived,
        automation: AutomationMode::Automated,
        clock: ClockControl::None,
        randomness: RandomnessControl::None,
        environment: AcceptanceEnvironment::Headless,
        platform_target: None,
        adapters: BTreeSet::new(),
        capabilities: BTreeSet::new(),
    }
}

pub(super) fn observation_id() -> ObservationId {
    ObservationId::parse("scenario.result").unwrap()
}

pub(super) fn observation_contract(expected: bool) -> ObservationContract {
    ObservationContract::new(
        observation_id(),
        ObservationRequirement::Required,
        ObservationUnit::Unitless,
        ObservationExpectation::Exact(ObservationValue::Bool(expected)),
        ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(b"outcome authority")),
    )
    .unwrap()
}

pub(super) fn policy() -> ScenarioEvidencePolicy {
    ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.outcome-evidence").unwrap(),
        OracleId::parse("oracle.outcome-evidence").unwrap(),
        vec![observation_id()],
        ObservationSetContract::new(vec![observation_contract(true)]).unwrap(),
        Vec::new(),
    )
    .unwrap()
}

pub(super) fn control() -> NegativeControl {
    NegativeControl {
        id: NegativeControlId::parse("control.outcome-detection").unwrap(),
        oracle_id: OracleId::parse("oracle.outcome-evidence").unwrap(),
        mutation_id: MutationId::parse("mutation.outcome-detection").unwrap(),
        mutation: "substitute false".to_owned(),
        expected_detection: "the scenario result mismatches".to_owned(),
    }
}

pub(super) fn controlled_policy() -> ScenarioEvidencePolicy {
    ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.outcome-evidence").unwrap(),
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

pub(super) fn typed_observation(policy: &ScenarioEvidencePolicy, actual: bool) -> TypedObservation {
    policy
        .observation_contract()
        .finalize(
            vec![ObservedObservation::new(
                observation_id(),
                ObservationUnit::Unitless,
                ObservationValue::Bool(actual),
            )],
            &ScenarioArtifactSet::default(),
        )
        .unwrap()
        .observations()[0]
        .clone()
}

pub(super) fn negative_control_evidence(
    policy: &ScenarioEvidencePolicy,
    outcome: MutationOutcome,
) -> NegativeControlEvidence {
    let control = control();
    let authority = authority(&metadata(), policy, ScenarioReviewStatus::Approved);
    let attempt = match outcome {
        MutationOutcome::Caught | MutationOutcome::Survived => {
            let actual = outcome == MutationOutcome::Survived;
            NegativeControlAttemptEvidence::observed(
                &authority,
                &control.id,
                vec![ObservedObservation::new(
                    observation_id(),
                    ObservationUnit::Unitless,
                    ObservationValue::Bool(actual),
                )],
                ScenarioArtifactSet::default(),
            )
            .unwrap()
        }
        MutationOutcome::Timeout | MutationOutcome::Unviable => {
            NegativeControlAttemptEvidence::without_observation(
                &authority,
                &control.id,
                ScenarioArtifactSet::default(),
            )
            .unwrap()
        }
    };
    let mutation = MutationEvidence::new(
        control.mutation_id.clone(),
        policy.negative_control_source(&control.id).unwrap(),
        attempt.digest().clone(),
        outcome,
    )
    .unwrap();
    NegativeControlEvidence::new(&authority, &control.id, mutation, attempt).unwrap()
}

pub(super) fn execution_id(metadata: &ScenarioMetadata) -> ScenarioExecutionId {
    ScenarioExecutionId::ordinary(metadata.scenario_id.clone())
}

pub(super) fn authority(
    metadata: &ScenarioMetadata,
    policy: &ScenarioEvidencePolicy,
    review_status: ScenarioReviewStatus,
) -> ScenarioEvidenceAuthority {
    ScenarioEvidenceAuthority::for_test(
        execution_id(metadata),
        metadata.clone(),
        policy.clone(),
        review_status,
    )
}

pub(super) fn completed(observations: Vec<TypedObservation>) -> CompletedScenarioEvidenceTestInput {
    let observations = observations
        .into_iter()
        .map(|observation| {
            ObservedObservation::new(
                observation.id().clone(),
                observation.contract().unit(),
                observation.actual().clone(),
            )
        })
        .collect();
    CompletedScenarioEvidenceTestInput {
        workspace_root: Some(PathBuf::from(WORKSPACE_ROOT)),
        installed_adapters: Vec::new(),
        capability_decision: crate::CapabilityExecutionDecision::for_test(
            execution_id(&metadata()),
            Vec::new(),
        ),
        observations,
        artifacts: ScenarioArtifactSet::default(),
        negative_controls: Vec::new(),
        failures: Vec::new(),
        skips: Vec::new(),
        duration: Duration::from_nanos(123),
        teardown: ScenarioTeardownReport::successful_for_test(),
    }
}

pub(super) fn derive(
    metadata: &ScenarioMetadata,
    policy: &ScenarioEvidencePolicy,
    review_status: ScenarioReviewStatus,
    evidence: CompletedScenarioEvidenceTestInput,
) -> Result<ScenarioOutcomeEvidence, ScenarioOutcomeEvidenceError> {
    ScenarioOutcomeEvidence::completed(
        &authority(metadata, policy, review_status),
        CompletedScenarioEvidence::for_test(evidence),
    )
}

#[test]
fn pass_is_derived_only_from_complete_matching_oracle_evidence() {
    let policy = policy();
    let metadata = metadata();
    let authority = authority(&metadata, &policy, ScenarioReviewStatus::Approved);
    let evidence = derive(
        &metadata,
        &policy,
        ScenarioReviewStatus::Approved,
        completed(vec![typed_observation(&policy, true)]),
    )
    .unwrap();

    assert_eq!(evidence.outcome(), ScenarioOutcome::Passed);
    assert_eq!(evidence.attempt(), 1);
    assert_eq!(evidence.duration(), Duration::from_nanos(123));
    assert!(evidence.teardown().is_success());
    assert_eq!(evidence.execution_id(), authority.execution_id());
    assert_eq!(evidence.authority_digest(), authority.digest());
}

#[test]
fn zero_observations_cannot_become_passed_evidence() {
    let policy = policy();
    let evidence = derive(
        &metadata(),
        &policy,
        ScenarioReviewStatus::Approved,
        completed(Vec::new()),
    )
    .unwrap();
    assert_eq!(evidence.outcome(), ScenarioOutcome::Failed);
    assert!(
        evidence
            .failures()
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::ObservationInventory)
    );
}

#[test]
fn mismatch_structured_failure_and_teardown_failure_are_failed() {
    let policy = policy();
    let mismatch = derive(
        &metadata(),
        &policy,
        ScenarioReviewStatus::Approved,
        completed(vec![typed_observation(&policy, false)]),
    )
    .unwrap();
    assert_eq!(mismatch.outcome(), ScenarioOutcome::Failed);

    let mut failed = completed(vec![typed_observation(&policy, true)]);
    failed.failures.push(
        ScenarioFailure::harness_contract(
            HarnessContractCode::parse("outcome.fixture-drift").unwrap(),
            "fixture changed during execution",
        )
        .unwrap(),
    );
    assert_eq!(
        derive(&metadata(), &policy, ScenarioReviewStatus::Approved, failed,)
            .unwrap()
            .outcome(),
        ScenarioOutcome::Failed
    );

    let mut teardown = completed(vec![typed_observation(&policy, true)]);
    teardown.teardown = ScenarioTeardownReport::failed_for_test(
        ScenarioTeardownPhase::ReapProcesses,
        "runtime-child",
        "child was not reaped",
    );
    assert_eq!(
        derive(
            &metadata(),
            &policy,
            ScenarioReviewStatus::Approved,
            teardown,
        )
        .unwrap()
        .outcome(),
        ScenarioOutcome::Failed
    );
}

#[test]
fn typed_runtime_skip_is_distinct_but_never_passes() {
    let policy = policy();
    let mut evidence = completed(Vec::new());
    evidence.skips.push(
        ScenarioSkip::runtime_step(
            ScenarioStepPhase::Scenario,
            ScenarioStepKind::Then,
            NonZeroUsize::new(9).unwrap(),
            "the result is observed",
            "a preceding step prevented execution",
        )
        .unwrap(),
    );

    let evidence = derive(
        &metadata(),
        &policy,
        ScenarioReviewStatus::Approved,
        evidence,
    )
    .unwrap();
    assert_eq!(evidence.outcome(), ScenarioOutcome::Skipped);
    assert_eq!(evidence.skips().len(), 1);
}

#[test]
fn partial_observations_before_a_runtime_skip_do_not_become_a_false_failure() {
    let base_policy = policy();
    let extra_id = ObservationId::parse("scenario.later-result").unwrap();
    let partial_policy = ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.outcome-evidence").unwrap(),
        OracleId::parse("oracle.outcome-evidence").unwrap(),
        vec![observation_id(), extra_id.clone()],
        ObservationSetContract::new(vec![
            observation_contract(true),
            ObservationContract::new(
                extra_id,
                ObservationRequirement::Required,
                ObservationUnit::Unitless,
                ObservationExpectation::Exact(ObservationValue::Bool(true)),
                ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(
                    b"later outcome authority",
                )),
            )
            .unwrap(),
        ])
        .unwrap(),
        Vec::new(),
    )
    .unwrap();
    let mut evidence = completed(vec![typed_observation(&base_policy, true)]);
    let skip = ScenarioSkip::runtime_step(
        ScenarioStepPhase::Scenario,
        ScenarioStepKind::Then,
        NonZeroUsize::new(9).unwrap(),
        "the later result is observed",
        "a preceding step prevented execution",
    )
    .unwrap();
    evidence.skips.push(skip.clone());

    let outcome = derive(
        &metadata(),
        &partial_policy,
        ScenarioReviewStatus::Approved,
        evidence,
    )
    .unwrap();
    assert_eq!(outcome.outcome(), ScenarioOutcome::Skipped);
    assert_eq!(outcome.observations().len(), 1);
    assert!(outcome.failures().is_empty());

    let mut mismatch = completed(vec![typed_observation(&base_policy, false)]);
    mismatch.skips.push(skip);
    let mismatch = derive(
        &metadata(),
        &partial_policy,
        ScenarioReviewStatus::Approved,
        mismatch,
    )
    .unwrap();
    assert_eq!(mismatch.outcome(), ScenarioOutcome::Failed);
    assert!(
        mismatch
            .failures()
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::ObservationMismatch)
    );
}

#[test]
fn every_negative_control_must_be_present_and_caught_for_pass() {
    let policy = controlled_policy();
    let missing = completed(vec![typed_observation(&policy, true)]);
    let missing_outcome = derive(
        &metadata(),
        &policy,
        ScenarioReviewStatus::Approved,
        missing,
    )
    .unwrap();
    assert_eq!(missing_outcome.outcome(), ScenarioOutcome::Failed);
    assert!(
        missing_outcome
            .failures()
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::EvidenceInventory)
    );

    let mut caught = completed(vec![typed_observation(&policy, true)]);
    caught
        .negative_controls
        .push(negative_control_evidence(&policy, MutationOutcome::Caught));
    assert_eq!(
        derive(&metadata(), &policy, ScenarioReviewStatus::Approved, caught,)
            .unwrap()
            .outcome(),
        ScenarioOutcome::Passed
    );

    for outcome in [
        MutationOutcome::Survived,
        MutationOutcome::Timeout,
        MutationOutcome::Unviable,
    ] {
        let mut evidence = completed(vec![typed_observation(&policy, true)]);
        evidence
            .negative_controls
            .push(negative_control_evidence(&policy, outcome));
        assert_eq!(
            derive(
                &metadata(),
                &policy,
                ScenarioReviewStatus::Approved,
                evidence,
            )
            .unwrap()
            .outcome(),
            ScenarioOutcome::Failed,
            "{outcome:?}"
        );
    }
}

#[test]
fn installed_adapter_readback_is_evidence_not_authored_metadata() {
    let policy = policy();
    let mut metadata = metadata();
    metadata.adapters.insert(ScenarioAdapter::RuntimePlay);
    metadata.clock = ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap());
    let exact_clock = InstalledClockControl::FixedSeconds {
        seconds_bits: (1.0_f32 / 60.0).to_bits(),
    };
    let report = InstalledAdapterReport::observed_for_test(
        ScenarioAdapter::RuntimePlay,
        PathBuf::from(WORKSPACE_ROOT),
        InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
        exact_clock,
        InstalledRandomnessControl::None,
    );
    let mut exact = completed(vec![typed_observation(&policy, true)]);
    exact.installed_adapters.push(report.clone());
    assert_eq!(
        derive(&metadata, &policy, ScenarioReviewStatus::Approved, exact,)
            .unwrap()
            .outcome(),
        ScenarioOutcome::Passed
    );

    let mut missing = completed(vec![typed_observation(&policy, true)]);
    assert_eq!(
        derive(
            &metadata,
            &policy,
            ScenarioReviewStatus::Approved,
            missing.clone(),
        )
        .unwrap()
        .outcome(),
        ScenarioOutcome::Failed
    );

    missing.installed_adapters.extend([report.clone(), report]);
    assert_eq!(
        derive(&metadata, &policy, ScenarioReviewStatus::Approved, missing,).unwrap_err(),
        ScenarioOutcomeEvidenceError::DuplicateAdapter(ScenarioAdapter::RuntimePlay)
    );
}

#[test]
fn capability_terminals_are_exact_zero_attempt_outcomes() {
    let mut metadata = metadata();
    metadata.capabilities.insert(ScenarioCapability::Gpu);
    let policy = policy();
    let authority = authority(&metadata, &policy, ScenarioReviewStatus::Approved);
    let unavailable_decision = unavailable_gpu_execution_decision(authority.execution_id().clone());

    let unavailable =
        ScenarioOutcomeEvidence::capability_unavailable(&authority, &unavailable_decision).unwrap();
    assert_eq!(unavailable.outcome(), ScenarioOutcome::Unavailable);
    assert_eq!(unavailable.attempt(), 0);
    assert_eq!(unavailable.duration(), Duration::ZERO);
    assert!(unavailable.observations().is_empty());

    let failed_decision = failed_gpu_execution_decision(authority.execution_id().clone());
    let failed = ScenarioOutcomeEvidence::capability_failed(&authority, &failed_decision).unwrap();
    assert_eq!(failed.outcome(), ScenarioOutcome::Failed);
    assert_eq!(failed.attempt(), 0);

    let mut other_metadata = metadata.clone();
    other_metadata.scenario_id = GherkinScenarioId::parse("outcome-evidence-other-001").unwrap();
    let foreign = unavailable_gpu_execution_decision(ScenarioExecutionId::ordinary(
        other_metadata.scenario_id,
    ));
    assert!(matches!(
        ScenarioOutcomeEvidence::capability_unavailable(&authority, &foreign),
        Err(ScenarioOutcomeEvidenceError::CapabilityExecutionIdentityMismatch { .. })
    ));
    assert!(matches!(
        ScenarioOutcomeEvidence::capability_unavailable(&authority, &failed_decision),
        Err(ScenarioOutcomeEvidenceError::CapabilityStatusMismatch { .. })
    ));
}

#[test]
fn disputed_and_approved_execution_authority_cannot_impersonate_each_other() {
    let metadata = metadata();
    let policy = policy();
    let disputed_authority = authority(&metadata, &policy, ScenarioReviewStatus::Disputed);
    let disputed = ScenarioOutcomeEvidence::disputed(&disputed_authority).unwrap();
    assert_eq!(disputed.outcome(), ScenarioOutcome::Disputed);
    assert_eq!(disputed.attempt(), 0);
    assert_eq!(disputed.duration(), Duration::ZERO);

    let approved_authority = authority(&metadata, &policy, ScenarioReviewStatus::Approved);
    assert!(matches!(
        ScenarioOutcomeEvidence::disputed(&approved_authority),
        Err(ScenarioOutcomeEvidenceError::ReviewStatusMismatch { .. })
    ));
    assert!(matches!(
        ScenarioOutcomeEvidence::completed(
            &disputed_authority,
            CompletedScenarioEvidence::for_test(completed(vec![typed_observation(&policy, true)])),
        ),
        Err(ScenarioOutcomeEvidenceError::ReviewStatusMismatch { .. })
    ));
}

#[test]
fn automated_evidence_rejects_manual_scenarios() {
    let mut metadata = metadata();
    metadata.automation = AutomationMode::Manual;
    let policy = policy();
    assert_eq!(
        derive(
            &metadata,
            &policy,
            ScenarioReviewStatus::Approved,
            completed(vec![typed_observation(&policy, true)]),
        )
        .unwrap_err(),
        ScenarioOutcomeEvidenceError::ManualScenario
    );
}

#[test]
fn typed_observation_from_another_contract_is_reevaluated_under_catalog_authority() {
    let policy = policy();
    let substituted = ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.outcome-evidence").unwrap(),
        OracleId::parse("oracle.outcome-evidence").unwrap(),
        vec![observation_id()],
        ObservationSetContract::new(vec![observation_contract(false)]).unwrap(),
        Vec::new(),
    )
    .unwrap();
    let evidence = derive(
        &metadata(),
        &policy,
        ScenarioReviewStatus::Approved,
        completed(vec![typed_observation(&substituted, false)]),
    )
    .unwrap();
    assert_eq!(evidence.outcome(), ScenarioOutcome::Failed);
    assert_eq!(
        evidence.observations()[0].contract(),
        policy
            .observation_contract()
            .contract(&observation_id())
            .unwrap()
    );
    assert_eq!(
        evidence.observations()[0].verdict(),
        super::ObservationVerdict::Mismatch
    );
}
