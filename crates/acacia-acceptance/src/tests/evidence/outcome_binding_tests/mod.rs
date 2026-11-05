use acacia_validation::{EvidenceDefinitionId, EvidenceDigest, OracleId};

use crate::{ScenarioReviewStatus, contract::ScenarioEvidencePolicy};

use super::{
    ObservationVerdict, ScenarioFailureCategory,
    artifact::{
        ArtifactLogicalPath, ArtifactMediaType, ScenarioArtifact, ScenarioArtifactId,
        ScenarioArtifactSet,
    },
    observation::{
        ExpectedValueAuthority, ObservationContract, ObservationExpectation, ObservationId,
        ObservationRequirement, ObservationSetContract, ObservationUnit, ObservationValue,
        ObservationValueKind, ObservedObservation,
    },
    outcome::ScenarioOutcome,
    outcome_tests::{completed, derive, metadata, observation_id},
};

#[test]
fn typed_observations_are_rebound_to_the_terminal_artifact_set() {
    let artifact = ScenarioArtifact::from_bytes(
        ScenarioArtifactId::parse("expected-result").unwrap(),
        ArtifactLogicalPath::parse("oracle/expected-result.json").unwrap(),
        ArtifactMediaType::parse("application/json").unwrap(),
        br#"{"result":true}"#,
    );
    let artifact_set = ScenarioArtifactSet::new(vec![artifact.clone()]).unwrap();
    let contract = ObservationContract::new(
        observation_id(),
        ObservationRequirement::Required,
        ObservationUnit::Unitless,
        ObservationExpectation::Exact(ObservationValue::Bool(true)),
        ExpectedValueAuthority::independent_artifact(
            artifact.id().clone(),
            artifact.digest().clone(),
        ),
    )
    .unwrap();
    let policy = ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.outcome-evidence").unwrap(),
        OracleId::parse("oracle.outcome-evidence").unwrap(),
        vec![observation_id()],
        ObservationSetContract::new(vec![contract]).unwrap(),
        Vec::new(),
    )
    .unwrap();
    let typed = policy
        .observation_contract()
        .finalize(
            vec![ObservedObservation::new(
                observation_id(),
                ObservationUnit::Unitless,
                ObservationValue::Bool(true),
            )],
            &artifact_set,
        )
        .unwrap()
        .observations()[0]
        .clone();

    let mut matching = completed(vec![typed.clone()]);
    matching.artifacts = artifact_set;
    assert_eq!(
        derive(
            &metadata(),
            &policy,
            ScenarioReviewStatus::Approved,
            matching,
        )
        .unwrap()
        .outcome(),
        ScenarioOutcome::Passed
    );

    let detached = derive(
        &metadata(),
        &policy,
        ScenarioReviewStatus::Approved,
        completed(vec![typed]),
    )
    .unwrap();
    assert_eq!(detached.outcome(), ScenarioOutcome::Failed);
    assert!(detached.observations().is_empty());
    assert!(
        detached
            .failures()
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::ObservationContract)
    );
}

#[test]
fn relational_observations_are_reevaluated_as_one_terminal_set() {
    let reference_id = ObservationId::parse("scenario.reference").unwrap();
    let result_id = observation_id();
    let contract = ObservationSetContract::new(vec![
        ObservationContract::new(
            reference_id.clone(),
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationExpectation::Exact(ObservationValue::Bool(true)),
            ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(b"reference")),
        )
        .unwrap(),
        ObservationContract::matches_observation(
            result_id.clone(),
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationValueKind::Bool,
            reference_id.clone(),
        )
        .unwrap(),
    ])
    .unwrap();
    let policy = ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.outcome-evidence").unwrap(),
        OracleId::parse("oracle.outcome-evidence").unwrap(),
        vec![result_id],
        contract.clone(),
        Vec::new(),
    )
    .unwrap();
    let first = contract
        .finalize(
            vec![
                ObservedObservation::new(
                    reference_id.clone(),
                    ObservationUnit::Unitless,
                    ObservationValue::Bool(true),
                ),
                ObservedObservation::new(
                    observation_id(),
                    ObservationUnit::Unitless,
                    ObservationValue::Bool(true),
                ),
            ],
            &ScenarioArtifactSet::default(),
        )
        .unwrap();
    let second = contract
        .finalize(
            vec![
                ObservedObservation::new(
                    reference_id.clone(),
                    ObservationUnit::Unitless,
                    ObservationValue::Bool(false),
                ),
                ObservedObservation::new(
                    observation_id(),
                    ObservationUnit::Unitless,
                    ObservationValue::Bool(false),
                ),
            ],
            &ScenarioArtifactSet::default(),
        )
        .unwrap();
    let transplanted = vec![
        second.observation(&reference_id).unwrap().clone(),
        first.observation(&observation_id()).unwrap().clone(),
    ];

    let evidence = derive(
        &metadata(),
        &policy,
        ScenarioReviewStatus::Approved,
        completed(transplanted),
    )
    .unwrap();
    assert_eq!(evidence.outcome(), ScenarioOutcome::Failed);
    assert_eq!(
        evidence
            .observations()
            .iter()
            .find(|observation| observation.id() == &observation_id())
            .unwrap()
            .verdict(),
        ObservationVerdict::Mismatch
    );
}
