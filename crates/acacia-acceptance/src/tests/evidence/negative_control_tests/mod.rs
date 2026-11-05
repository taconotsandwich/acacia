use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioId, MutationEvidence, MutationId,
    MutationOutcome, MutationSource, NegativeControl, NegativeControlId, OracleId,
};

use crate::{
    ScenarioReviewStatus,
    contract::{ScenarioEvidenceAuthority, ScenarioEvidencePolicy, ScenarioNegativeControlBinding},
};

use super::{
    artifact::{
        ArtifactLogicalPath, ArtifactMediaType, ScenarioArtifact, ScenarioArtifactId,
        ScenarioArtifactSet,
    },
    negative_control::{
        NegativeControlAttemptEvidence, NegativeControlEvidence, NegativeControlEvidenceError,
    },
    observation::{
        ExpectedValueAuthority, ObservationContract, ObservationExpectation, ObservationId,
        ObservationRequirement, ObservationSetContract, ObservationSetError, ObservationUnit,
        ObservationValue, ObservationValueKind, ObservationVerdict, ObservedObservation,
        TypedObservation,
    },
    outcome_tests::{authority as outcome_authority, metadata},
};

fn control() -> NegativeControl {
    NegativeControl {
        id: NegativeControlId::parse("physics.wrong-gravity-sign").unwrap(),
        oracle_id: OracleId::parse("physics.reference-model").unwrap(),
        mutation_id: MutationId::parse("physics.gravity-sign").unwrap(),
        mutation: "invert gravity acceleration".to_owned(),
        expected_detection: "reference trajectory rejects the inverted sign".to_owned(),
    }
}

fn observation_id(value: &str) -> ObservationId {
    ObservationId::parse(value).unwrap()
}

fn contract() -> ObservationContract {
    ObservationContract::new(
        observation_id("physics.position-y"),
        ObservationRequirement::Required,
        ObservationUnit::Unitless,
        ObservationExpectation::Exact(ObservationValue::I64(10)),
        ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(b"reviewed oracle")),
    )
    .unwrap()
}

fn policy() -> ScenarioEvidencePolicy {
    let observation_id = observation_id("physics.position-y");
    ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.physics-gravity").unwrap(),
        OracleId::parse("physics.reference-model").unwrap(),
        vec![observation_id.clone()],
        ObservationSetContract::new(vec![contract()]).unwrap(),
        vec![ScenarioNegativeControlBinding::new(
            control(),
            observation_id,
        )],
    )
    .unwrap()
}

fn relational_policy() -> ScenarioEvidencePolicy {
    let position_id = observation_id("physics.position-y");
    let reference_id = observation_id("physics.reference-y");
    let reference = ObservationContract::new(
        reference_id.clone(),
        ObservationRequirement::Required,
        ObservationUnit::Unitless,
        ObservationExpectation::Exact(ObservationValue::I64(10)),
        ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(
            b"reviewed relational reference",
        )),
    )
    .unwrap();
    let position = ObservationContract::matches_observation(
        position_id.clone(),
        ObservationRequirement::Required,
        ObservationUnit::Unitless,
        ObservationValueKind::I64,
        reference_id,
    )
    .unwrap();
    ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.physics-relational").unwrap(),
        OracleId::parse("physics.reference-model").unwrap(),
        vec![position_id.clone()],
        ObservationSetContract::new(vec![position, reference]).unwrap(),
        vec![ScenarioNegativeControlBinding::new(control(), position_id)],
    )
    .unwrap()
}

fn approved_authority(policy: &ScenarioEvidencePolicy) -> ScenarioEvidenceAuthority {
    outcome_authority(&metadata(), policy, ScenarioReviewStatus::Approved)
}

fn observed(actual: i64) -> ObservedObservation {
    ObservedObservation::new(
        observation_id("physics.position-y"),
        ObservationUnit::Unitless,
        ObservationValue::I64(actual),
    )
}

fn observed_attempt(
    authority: &ScenarioEvidenceAuthority,
    actual: i64,
) -> NegativeControlAttemptEvidence {
    NegativeControlAttemptEvidence::observed(
        authority,
        &control().id,
        vec![observed(actual)],
        ScenarioArtifactSet::default(),
    )
    .unwrap()
}

fn unobserved_attempt(authority: &ScenarioEvidenceAuthority) -> NegativeControlAttemptEvidence {
    NegativeControlAttemptEvidence::without_observation(
        authority,
        &control().id,
        ScenarioArtifactSet::default(),
    )
    .unwrap()
}

fn relational_attempt(
    authority: &ScenarioEvidenceAuthority,
    reference_actual: i64,
) -> NegativeControlAttemptEvidence {
    NegativeControlAttemptEvidence::observed(
        authority,
        &control().id,
        vec![
            observed(-10),
            ObservedObservation::new(
                observation_id("physics.reference-y"),
                ObservationUnit::Unitless,
                ObservationValue::I64(reference_actual),
            ),
        ],
        ScenarioArtifactSet::default(),
    )
    .unwrap()
}

fn artifact_set(bytes: &[u8]) -> ScenarioArtifactSet {
    ScenarioArtifactSet::new(vec![ScenarioArtifact::from_bytes(
        ScenarioArtifactId::parse("attempt.capture").unwrap(),
        ArtifactLogicalPath::parse("captures/attempt.bin").unwrap(),
        ArtifactMediaType::parse("application/octet-stream").unwrap(),
        bytes,
    )])
    .unwrap()
}

fn attempt_with_artifact(
    authority: &ScenarioEvidenceAuthority,
    bytes: &[u8],
) -> NegativeControlAttemptEvidence {
    NegativeControlAttemptEvidence::observed(
        authority,
        &control().id,
        vec![observed(-10)],
        artifact_set(bytes),
    )
    .unwrap()
}

fn mutation(
    source: MutationSource,
    mutation_id: MutationId,
    attempt: &NegativeControlAttemptEvidence,
    outcome: MutationOutcome,
) -> MutationEvidence {
    MutationEvidence::new(mutation_id, source, attempt.digest().clone(), outcome).unwrap()
}

fn catalog_mutation(
    authority: &ScenarioEvidenceAuthority,
    attempt: &NegativeControlAttemptEvidence,
    outcome: MutationOutcome,
) -> MutationEvidence {
    let catalog = control();
    mutation(
        authority
            .policy()
            .negative_control_source(&catalog.id)
            .unwrap(),
        catalog.mutation_id,
        attempt,
        outcome,
    )
}

fn assert_attempt_transplant_rejected(
    authority: &ScenarioEvidenceAuthority,
    stale_attempt: NegativeControlAttemptEvidence,
    current_attempt: NegativeControlAttemptEvidence,
) {
    assert_ne!(stale_attempt.digest(), current_attempt.digest());
    let stale_mutation = catalog_mutation(authority, &stale_attempt, MutationOutcome::Caught);
    assert!(matches!(
        NegativeControlEvidence::new(authority, &control().id, stale_mutation, current_attempt),
        Err(NegativeControlEvidenceError::InvalidMutationEvidence(_))
    ));
}

#[test]
fn caught_control_requires_the_catalog_bound_mismatch() {
    let policy = policy();
    let authority = approved_authority(&policy);
    let catalog = control();
    let attempt = observed_attempt(&authority, -10);
    let observed = attempt
        .observations()
        .unwrap()
        .observation(&observation_id("physics.position-y"))
        .unwrap()
        .clone();
    let mutation = catalog_mutation(&authority, &attempt, MutationOutcome::Caught);
    let evidence =
        NegativeControlEvidence::new(&authority, &catalog.id, mutation.clone(), attempt.clone())
            .unwrap();

    assert_eq!(evidence.control_id(), &catalog.id);
    assert_eq!(evidence.mutation_id(), &catalog.mutation_id);
    assert_eq!(evidence.oracle_id(), &catalog.oracle_id);
    assert_eq!(
        evidence.observation_id(),
        &observation_id("physics.position-y")
    );
    assert_eq!(evidence.mutation(), &mutation);
    assert_eq!(evidence.attempt(), &attempt);
    assert_eq!(evidence.observation(), Some(&observed));
}

#[test]
fn survived_control_requires_the_catalog_bound_match() {
    let policy = policy();
    let authority = approved_authority(&policy);
    let catalog = control();
    let attempt = observed_attempt(&authority, 10);
    let evidence = NegativeControlEvidence::new(
        &authority,
        &catalog.id,
        catalog_mutation(&authority, &attempt, MutationOutcome::Survived),
        attempt,
    )
    .unwrap();

    assert_eq!(
        evidence.observation().map(TypedObservation::verdict),
        Some(ObservationVerdict::Match)
    );
}

#[test]
fn caught_and_survived_reject_substituted_verdicts() {
    let policy = policy();
    let authority = approved_authority(&policy);
    let catalog = control();
    for (outcome, actual, verdict, expected) in [
        (
            MutationOutcome::Caught,
            10,
            ObservationVerdict::Match,
            ObservationVerdict::Mismatch,
        ),
        (
            MutationOutcome::Survived,
            -10,
            ObservationVerdict::Mismatch,
            ObservationVerdict::Match,
        ),
    ] {
        let attempt = observed_attempt(&authority, actual);
        assert_eq!(
            NegativeControlEvidence::new(
                &authority,
                &catalog.id,
                catalog_mutation(&authority, &attempt, outcome),
                attempt,
            )
            .unwrap_err(),
            NegativeControlEvidenceError::ObservationVerdictMismatch {
                outcome,
                expected,
                evidence: verdict,
            }
        );
    }
}

#[test]
fn detected_outcomes_reject_missing_observations() {
    let policy = policy();
    let authority = approved_authority(&policy);
    let catalog = control();
    for outcome in [MutationOutcome::Caught, MutationOutcome::Survived] {
        let attempt = unobserved_attempt(&authority);
        assert_eq!(
            NegativeControlEvidence::new(
                &authority,
                &catalog.id,
                catalog_mutation(&authority, &attempt, outcome),
                attempt,
            )
            .unwrap_err(),
            NegativeControlEvidenceError::ObservationRequired { outcome }
        );
    }
}

#[test]
fn timeout_and_unviable_require_observation_absence() {
    let policy = policy();
    let authority = approved_authority(&policy);
    let catalog = control();
    for outcome in [MutationOutcome::Timeout, MutationOutcome::Unviable] {
        let absent = unobserved_attempt(&authority);
        NegativeControlEvidence::new(
            &authority,
            &catalog.id,
            catalog_mutation(&authority, &absent, outcome),
            absent,
        )
        .unwrap();

        let observed = observed_attempt(&authority, -10);
        assert_eq!(
            NegativeControlEvidence::new(
                &authority,
                &catalog.id,
                catalog_mutation(&authority, &observed, outcome),
                observed,
            )
            .unwrap_err(),
            NegativeControlEvidenceError::ObservationForbidden {
                outcome,
                observation_id: observation_id("physics.position-y"),
            }
        );
    }
}

#[test]
fn unknown_control_and_mutation_identity_substitutions_are_rejected() {
    let policy = policy();
    let authority = approved_authority(&policy);
    let catalog = control();
    let attempt = observed_attempt(&authority, -10);
    let unknown = NegativeControlId::parse("physics.other-control").unwrap();
    assert_eq!(
        NegativeControlEvidence::new(
            &authority,
            &unknown,
            catalog_mutation(&authority, &attempt, MutationOutcome::Caught),
            attempt.clone(),
        )
        .unwrap_err(),
        NegativeControlEvidenceError::UnknownControl {
            control_id: unknown.clone(),
        }
    );

    let substituted_mutation_id = MutationId::parse("physics.other-mutation").unwrap();
    assert_eq!(
        NegativeControlEvidence::new(
            &authority,
            &catalog.id,
            mutation(
                policy.negative_control_source(&catalog.id).unwrap(),
                substituted_mutation_id.clone(),
                &attempt,
                MutationOutcome::Caught,
            ),
            attempt,
        )
        .unwrap_err(),
        NegativeControlEvidenceError::MutationIdMismatch {
            catalog: catalog.mutation_id,
            evidence: substituted_mutation_id,
        }
    );
}

#[test]
fn mutation_stimulus_and_oracle_input_substitutions_are_rejected() {
    let policy = policy();
    let authority = approved_authority(&policy);
    let catalog = control();
    let attempt = observed_attempt(&authority, -10);
    let substituted_control_id = NegativeControlId::parse("physics.other-control").unwrap();
    assert_eq!(
        NegativeControlEvidence::new(
            &authority,
            &catalog.id,
            mutation(
                MutationSource::control_stimulus(
                    substituted_control_id.clone(),
                    b"substituted control",
                ),
                catalog.mutation_id.clone(),
                &attempt,
                MutationOutcome::Caught,
            ),
            attempt.clone(),
        )
        .unwrap_err(),
        NegativeControlEvidenceError::ControlIdMismatch {
            catalog: catalog.id.clone(),
            evidence: substituted_control_id,
        }
    );

    let stale = MutationEvidence::new(
        catalog.mutation_id,
        policy.negative_control_source(&catalog.id).unwrap(),
        EvidenceDigest::from_bytes(b"stale oracle input"),
        MutationOutcome::Caught,
    )
    .unwrap();
    assert!(matches!(
        NegativeControlEvidence::new(&authority, &catalog.id, stale, attempt),
        Err(NegativeControlEvidenceError::InvalidMutationEvidence(_))
    ));
}

#[test]
fn mutation_stimulus_kind_and_digest_are_catalog_bound() {
    let policy = policy();
    let authority = approved_authority(&policy);
    let catalog = control();
    let attempt = observed_attempt(&authority, -10);
    let code_source = MutationEvidence::new(
        catalog.mutation_id.clone(),
        MutationSource::code_under_test(EvidenceDigest::from_bytes(b"product source")),
        attempt.digest().clone(),
        MutationOutcome::Caught,
    )
    .unwrap();
    assert_eq!(
        NegativeControlEvidence::new(&authority, &catalog.id, code_source, attempt.clone())
            .unwrap_err(),
        NegativeControlEvidenceError::MutationSourceNotControlStimulus
    );

    let substituted_stimulus = MutationEvidence::new(
        catalog.mutation_id,
        MutationSource::control_stimulus(
            catalog.id.clone(),
            b"different bytes under the same control ID",
        ),
        attempt.digest().clone(),
        MutationOutcome::Caught,
    )
    .unwrap();
    assert!(matches!(
        NegativeControlEvidence::new(&authority, &catalog.id, substituted_stimulus, attempt),
        Err(NegativeControlEvidenceError::InvalidMutationEvidence(_))
    ));
}

#[test]
fn negative_control_attempt_binds_same_id_observations_to_the_catalog_contract() {
    let policy = policy();
    let authority = approved_authority(&policy);
    let catalog = control();
    let attempt = observed_attempt(&authority, -10);
    let typed = attempt
        .observations()
        .unwrap()
        .observation(&observation_id("physics.position-y"))
        .unwrap();

    assert_eq!(
        typed.contract(),
        policy
            .observation_contract()
            .contract(&observation_id("physics.position-y"))
            .unwrap()
    );
    NegativeControlEvidence::new(
        &authority,
        &catalog.id,
        catalog_mutation(&authority, &attempt, MutationOutcome::Caught),
        attempt,
    )
    .unwrap();
}

#[test]
fn negative_control_attempt_rejects_a_different_observation_identity() {
    let policy = policy();
    let authority = approved_authority(&policy);
    let catalog = control();
    let foreign_id = observation_id("physics.velocity-y");
    let error = NegativeControlAttemptEvidence::observed(
        &authority,
        &catalog.id,
        vec![ObservedObservation::new(
            foreign_id.clone(),
            ObservationUnit::Unitless,
            ObservationValue::I64(-10),
        )],
        ScenarioArtifactSet::default(),
    )
    .unwrap_err();
    let NegativeControlEvidenceError::InvalidObservationSet(ObservationSetError::Inventory {
        missing,
        unexpected,
        duplicate,
    }) = error
    else {
        panic!("foreign observation identity must fail the exact attempt inventory");
    };
    assert_eq!(missing, vec![observation_id("physics.position-y")]);
    assert_eq!(unexpected, vec![foreign_id]);
    assert!(duplicate.is_empty());
}

#[test]
fn negative_control_attempt_cannot_replay_across_execution_authorities() {
    let policy = policy();
    let source_authority = approved_authority(&policy);
    let attempt = observed_attempt(&source_authority, -10);
    let mutation = catalog_mutation(&source_authority, &attempt, MutationOutcome::Caught);

    let mut foreign_metadata = metadata();
    foreign_metadata.scenario_id = GherkinScenarioId::parse("outcome-evidence-002").unwrap();
    let foreign_authority =
        outcome_authority(&foreign_metadata, &policy, ScenarioReviewStatus::Approved);

    assert_ne!(
        attempt.execution_id(),
        foreign_authority.execution_id(),
        "the replay control must cross an execution identity"
    );
    assert_eq!(
        NegativeControlEvidence::new(&foreign_authority, &control().id, mutation, attempt)
            .unwrap_err(),
        NegativeControlEvidenceError::AttemptAuthorityMismatch
    );
}

#[test]
fn changed_raw_actuals_invalidate_a_stale_mutation_result() {
    let policy = policy();
    let authority = approved_authority(&policy);
    assert_attempt_transplant_rejected(
        &authority,
        observed_attempt(&authority, -10),
        observed_attempt(&authority, -11),
    );
}

#[test]
fn changed_relational_reference_observations_invalidate_a_stale_mutation_result() {
    let policy = relational_policy();
    let authority = approved_authority(&policy);
    assert_attempt_transplant_rejected(
        &authority,
        relational_attempt(&authority, 10),
        relational_attempt(&authority, 11),
    );
}

#[test]
fn changed_artifact_bytes_invalidate_a_stale_mutation_result() {
    let policy = policy();
    let authority = approved_authority(&policy);
    assert_attempt_transplant_rejected(
        &authority,
        attempt_with_artifact(&authority, b"artifact version one"),
        attempt_with_artifact(&authority, b"artifact version two"),
    );
}
