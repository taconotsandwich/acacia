use acacia_validation::{EvidenceDigest, OracleClass, OracleIndependence, RequirementCriticality};

use super::{
    ScenarioCatalog, ScenarioCatalogEntry, ScenarioEvidenceAuthority, ScenarioEvidencePolicy,
    ScenarioReviewStatus, TestAuthorityScenario,
    policy_tests::{
        catalog_entry, classification, evidence_id, exact_contract, observation_id, oracle_id,
    },
};
use crate::evidence::{
    ExpectedValueAuthority, ObservationContract, ObservationExpectation, ObservationRequirement,
    ObservationSetContract, ObservationUnit, ObservationValue, ObservationValueKind,
    ScenarioArtifactId,
};
use crate::{ScenarioCaseId, ScenarioCaseMetadata, ScenarioExecutionId};

fn reviewed_corpus_digest() -> EvidenceDigest {
    EvidenceDigest::from_bytes(b"reviewed authority test corpus")
}

fn evidence_authority(
    entry: &ScenarioCatalogEntry,
    execution_id: ScenarioExecutionId,
    metadata: &crate::ScenarioMetadata,
    corpus_digest: &EvidenceDigest,
) -> Result<ScenarioEvidenceAuthority, String> {
    entry.evidence_authority(
        execution_id,
        metadata,
        entry
            .reviewed_source_path
            .as_deref()
            .expect("authority tests use source-bound catalog entries"),
        entry
            .reviewed_source_digest
            .as_ref()
            .expect("authority tests use source-bound catalog entries"),
        corpus_digest,
    )
}

#[test]
fn catalog_joins_oracle_independence_to_exact_expected_value_authority() {
    let mut relational = catalog_entry(
        "relational-independent-001",
        "acceptance.relational-independent",
        "oracle.relational-independent",
        Vec::new(),
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Required,
            OracleClass::Metamorphic,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    let reference_id = observation_id("scenario.reference");
    let result_id = observation_id("scenario.result");
    relational.evidence_policy = ScenarioEvidencePolicy::new(
        evidence_id("acceptance.relational-independent"),
        oracle_id("oracle.relational-independent"),
        vec![result_id.clone()],
        ObservationSetContract::new(vec![
            exact_contract(
                reference_id.as_str(),
                ObservationRequirement::Required,
                ObservationUnit::Unitless,
                ObservationValue::Bool(true),
                "relational-reference",
            ),
            ObservationContract::matches_observation(
                result_id,
                ObservationRequirement::Required,
                ObservationUnit::Unitless,
                ObservationValueKind::Bool,
                reference_id,
            )
            .unwrap(),
        ])
        .unwrap(),
        Vec::new(),
    )
    .unwrap();
    assert!(
        ScenarioCatalog::new(vec![relational])
            .unwrap_err()
            .contains("independently-derived")
    );

    let mut automated_human = catalog_entry(
        "automated-human-001",
        "acceptance.automated-human",
        "oracle.automated-human",
        Vec::new(),
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Required,
            OracleClass::ReferenceModel,
            OracleIndependence::IndependentlyDerived,
        ),
    );
    automated_human.evidence_policy = ScenarioEvidencePolicy::new(
        evidence_id("acceptance.automated-human"),
        oracle_id("oracle.automated-human"),
        vec![observation_id("scenario.result")],
        ObservationSetContract::new(vec![
            ObservationContract::new(
                observation_id("scenario.result"),
                ObservationRequirement::Required,
                ObservationUnit::Unitless,
                ObservationExpectation::Exact(ObservationValue::Bool(true)),
                ExpectedValueAuthority::human_judgment_artifact(
                    ScenarioArtifactId::parse("human-review").unwrap(),
                    EvidenceDigest::from_bytes(b"human review"),
                ),
            )
            .unwrap(),
        ])
        .unwrap(),
        Vec::new(),
    )
    .unwrap();
    assert!(
        ScenarioCatalog::new(vec![automated_human])
            .unwrap_err()
            .contains("cannot use human-judgment")
    );

    let external_label_with_literal = catalog_entry(
        "external-literal-001",
        "acceptance.external-literal",
        "oracle.external-literal",
        Vec::new(),
        classification(
            ScenarioReviewStatus::Approved,
            RequirementCriticality::Required,
            OracleClass::ExternalConformance,
            OracleIndependence::ExternalAuthority,
        ),
    );
    assert!(
        ScenarioCatalog::new(vec![external_label_with_literal])
            .unwrap_err()
            .contains("external-authority")
    );
}

#[test]
fn execution_authority_is_sealed_to_one_catalog_entry_and_execution_identity() {
    let scenario = TestAuthorityScenario::HeadlessA;
    let catalog =
        ScenarioCatalog::from_test_authority(&[(scenario, ScenarioReviewStatus::Approved)])
            .unwrap();
    let metadata = scenario.metadata();
    let execution_id = ScenarioExecutionId::ordinary(metadata.scenario_id.clone());
    let authority = evidence_authority(
        &catalog.entries()[0],
        execution_id.clone(),
        &metadata,
        &reviewed_corpus_digest(),
    )
    .unwrap();
    assert_eq!(authority.execution_id(), &execution_id);
    assert_eq!(authority.metadata(), &metadata);
    assert_eq!(authority.review_status(), ScenarioReviewStatus::Approved);

    let disputed_catalog =
        ScenarioCatalog::from_test_authority(&[(scenario, ScenarioReviewStatus::Disputed)])
            .unwrap();
    let disputed = evidence_authority(
        &disputed_catalog.entries()[0],
        execution_id.clone(),
        &metadata,
        &reviewed_corpus_digest(),
    )
    .unwrap();
    assert_ne!(authority.digest(), disputed.digest());

    let mut changed_source = catalog.entries()[0].clone();
    changed_source.reviewed_source_digest = Some(EvidenceDigest::from_bytes(
        b"changed reviewed scenario source",
    ));
    let changed_source = evidence_authority(
        &changed_source,
        execution_id.clone(),
        &metadata,
        &reviewed_corpus_digest(),
    )
    .unwrap();
    assert_ne!(authority.digest(), changed_source.digest());

    let changed_corpus_digest = EvidenceDigest::from_bytes(b"changed reviewed corpus");
    let changed_corpus = evidence_authority(
        &catalog.entries()[0],
        execution_id.clone(),
        &metadata,
        &changed_corpus_digest,
    )
    .unwrap();
    assert_ne!(authority.digest(), changed_corpus.digest());

    let mut substituted = metadata;
    substituted.clock = crate::ClockControl::Wall;
    assert!(
        evidence_authority(
            &catalog.entries()[0],
            execution_id,
            &substituted,
            &reviewed_corpus_digest(),
        )
        .unwrap_err()
        .contains("differs from its closed catalog entry")
    );
}

#[test]
fn execution_authority_rejects_foreign_and_unlisted_execution_identities() {
    let scenario = TestAuthorityScenario::HeadlessA;
    let catalog =
        ScenarioCatalog::from_test_authority(&[(scenario, ScenarioReviewStatus::Approved)])
            .unwrap();
    let entry = &catalog.entries()[0];
    let metadata = scenario.metadata();
    let foreign = ScenarioExecutionId::ordinary(
        acacia_validation::GherkinScenarioId::parse("authority-foreign-001").unwrap(),
    );
    assert!(
        evidence_authority(entry, foreign, &metadata, &reviewed_corpus_digest(),)
            .unwrap_err()
            .contains("absent from metadata")
    );

    let mut outline = metadata;
    outline.cases = vec![
        ScenarioCaseMetadata::reviewed(ScenarioCaseId::parse("reviewed-row").unwrap(), 1).unwrap(),
    ];
    let unlisted = ScenarioExecutionId::outline(
        outline.scenario_id.clone(),
        ScenarioCaseId::parse("unlisted-row").unwrap(),
    );
    assert!(
        evidence_authority(entry, unlisted, &outline, &reviewed_corpus_digest(),)
            .unwrap_err()
            .contains("absent from metadata")
    );
}
