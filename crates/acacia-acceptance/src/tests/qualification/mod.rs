use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, MutationId, NegativeControl, NegativeControlId,
    RequirementId, ValidationOutcome,
};

use super::{
    TrustedRepository, acceptance_catalog, catalog_from_metadata, qualify_acceptance_report,
    test_support::{
        TEST_REVISION, TempRepository, approved_catalog, automated, automated_report,
        automated_report_with_catalog_digest, catalog_with_statuses, envelope_for_reviewed,
        exact_run_provenance, feature_snapshot, fixture, fixtures, qualify, reviewed_corpus,
        scenario,
    },
};
use crate::{
    AcceptanceEnvironment, ExpectedValueAuthority, ObservationContract, ObservationExpectation,
    ObservationId, ObservationRequirement, ObservationSetContract, ObservationUnit,
    ObservationValue, ScenarioReviewStatus,
    contract::{ScenarioEvidencePolicy, ScenarioNegativeControlBinding, TestAuthorityScenario},
    fixture::fixture_content_digest,
};

#[test]
fn reviewed_acceptance_catalog_covers_the_exact_feature_inventory() {
    let repository = TempRepository::new();
    scenario(&repository, TestAuthorityScenario::HeadlessA);
    scenario(&repository, TestAuthorityScenario::HeadlessB);
    scenario(&repository, TestAuthorityScenario::Gpu);
    let reviewed = reviewed_corpus(&repository);
    let catalog = acceptance_catalog(&reviewed, TEST_REVISION).unwrap();
    let expected_requirements = reviewed
        .metadata()
        .iter()
        .map(|scenario| scenario.requirement_id.clone())
        .collect::<BTreeSet<_>>();
    let actual_requirements = catalog
        .requirements
        .iter()
        .map(|requirement| requirement.id.clone())
        .collect::<BTreeSet<_>>();
    let actual_evidence = catalog
        .requirements
        .iter()
        .flat_map(|requirement| requirement.evidence.iter())
        .map(|evidence| evidence.id.clone())
        .collect::<BTreeSet<_>>();
    let expected_evidence = reviewed
        .catalog()
        .entries()
        .iter()
        .map(|entry| entry.evidence_id().clone())
        .collect::<BTreeSet<_>>();

    assert!(catalog.completeness.is_complete());
    assert_eq!(actual_requirements, expected_requirements);
    assert_eq!(actual_evidence, expected_evidence);
}

#[test]
fn complete_selected_suite_qualifies_its_exact_scope() {
    let repository = TempRepository::new();
    let metadata = vec![
        scenario(&repository, TestAuthorityScenario::HeadlessA),
        scenario(&repository, TestAuthorityScenario::HeadlessB),
    ];
    let qualification = qualify(&repository, &metadata, &fixtures(&metadata)).unwrap();

    assert!(qualification.qualifies_scope());
    assert_eq!(qualification.catalog.requirements.len(), 2);
    assert_eq!(qualification.evidence.mappings().len(), 2);
    let oracle_ids = qualification
        .evidence
        .mappings()
        .iter()
        .map(|mapping| mapping.oracle_id().clone())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        oracle_ids,
        BTreeSet::from([
            TestAuthorityScenario::HeadlessA.oracle_id(),
            TestAuthorityScenario::HeadlessB.oracle_id(),
        ])
    );
    let catalog_oracle_ids = qualification
        .catalog
        .requirements
        .iter()
        .flat_map(|requirement| requirement.oracles.iter())
        .map(|oracle| oracle.id.clone())
        .collect::<BTreeSet<_>>();
    assert_eq!(catalog_oracle_ids, oracle_ids);
    let definition_ids = qualification
        .evidence
        .mappings()
        .iter()
        .map(|mapping| mapping.definition_id().clone())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        definition_ids,
        BTreeSet::from([
            EvidenceDefinitionId::parse("acceptance.authority-headless-a-001").unwrap(),
            EvidenceDefinitionId::parse("acceptance.authority-headless-b-001").unwrap(),
        ])
    );
    assert!(qualification.evidence.mappings().iter().all(|mapping| {
        metadata
            .iter()
            .all(|scenario| mapping.oracle_id().as_str() != scenario.scenario_id.as_str())
    }));
    assert_eq!(
        qualification.assessment.outcome(),
        ValidationOutcome::Passed
    );
    let source = &qualification.catalog.requirements[0].sources[0];
    assert!(source.document.starts_with(super::INVENTORY_DOCUMENT));
    assert!(source.locator.contains("line 4: scenario"));
}

#[test]
fn formal_catalog_digest_binds_observation_policy_tolerance() {
    let repository = TempRepository::new();
    let scenario = TestAuthorityScenario::HeadlessA;
    let metadata = vec![super::test_support::scenario(&repository, scenario)];
    let statuses = [(scenario, ScenarioReviewStatus::Approved)];
    let base = approved_catalog(&repository)
        .with_test_evidence_policy(scenario, tolerance_policy(scenario, 0.25))
        .unwrap();
    let changed = crate::ScenarioCatalog::from_test_authority(&statuses)
        .unwrap()
        .with_test_evidence_policy(scenario, tolerance_policy(scenario, 0.5))
        .unwrap();
    let snapshot = feature_snapshot(&repository);
    let base_reviewed = base
        .review_for_tests(repository.root(), snapshot.clone())
        .unwrap();
    let changed_reviewed = changed
        .review_for_tests(repository.root(), snapshot)
        .unwrap();

    let digest = |reviewed: &crate::ReviewedFeatureCorpus| {
        let trusted = TrustedRepository::open(reviewed).unwrap();
        catalog_from_metadata(
            &trusted,
            reviewed.catalog(),
            &metadata,
            TEST_REVISION,
            Some(automated(AcceptanceEnvironment::Headless)),
        )
        .unwrap()
        .digest()
        .unwrap()
    };

    assert_ne!(digest(&base_reviewed), digest(&changed_reviewed));
}

#[test]
fn formal_catalog_projects_the_bound_negative_control_definition() {
    let repository = TempRepository::new();
    let scenario = TestAuthorityScenario::HeadlessA;
    let metadata = vec![super::test_support::scenario(&repository, scenario)];
    let control = NegativeControl {
        id: NegativeControlId::parse("control.projected").unwrap(),
        oracle_id: scenario.oracle_id(),
        mutation_id: MutationId::parse("mutation.projected").unwrap(),
        mutation: "substitute the reviewed result".to_owned(),
        expected_detection: "the bound scenario result mismatches".to_owned(),
    };
    let catalog = approved_catalog(&repository)
        .with_test_evidence_policy(
            scenario,
            tolerance_policy_with_bindings(
                scenario,
                0.25,
                vec![ScenarioNegativeControlBinding::new(
                    control.clone(),
                    ObservationId::parse("scenario.result").unwrap(),
                )],
            ),
        )
        .unwrap();
    let reviewed = catalog
        .review_for_tests(repository.root(), feature_snapshot(&repository))
        .unwrap();
    let trusted = TrustedRepository::open(&reviewed).unwrap();
    let formal = catalog_from_metadata(
        &trusted,
        reviewed.catalog(),
        &metadata,
        TEST_REVISION,
        Some(automated(AcceptanceEnvironment::Headless)),
    )
    .unwrap();

    assert_eq!(formal.requirements[0].negative_controls, vec![control]);
}

#[test]
fn other_execution_targets_do_not_poison_a_complete_partition() {
    let repository = TempRepository::new();
    let deterministic = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let manual = scenario(&repository, TestAuthorityScenario::ManualHeadless);
    let metadata = vec![deterministic.clone(), manual.clone()];
    let qualification = qualify(&repository, &metadata, &fixtures(&metadata)).unwrap();
    assert_eq!(
        qualification.target,
        automated(AcceptanceEnvironment::Headless)
    );
    assert_eq!(qualification.catalog.requirements.len(), 1);
    assert_eq!(
        qualification.catalog.requirements[0].id,
        deterministic.requirement_id
    );
    assert!(
        qualification
            .assessment
            .requirements
            .iter()
            .all(|assessment| assessment.requirement_id != manual.requirement_id)
    );
    assert_eq!(
        qualification.assessment.outcome(),
        ValidationOutcome::Passed
    );
    assert!(qualification.qualifies_scope());
}

#[test]
fn full_target_qualification_preserves_disputed_rows() {
    let repository = TempRepository::new();
    let metadata = vec![
        scenario(&repository, TestAuthorityScenario::HeadlessA),
        scenario(&repository, TestAuthorityScenario::HeadlessB),
    ];
    let catalog = catalog_with_statuses(
        &repository,
        &[(
            TestAuthorityScenario::HeadlessB,
            ScenarioReviewStatus::Disputed,
        )],
    );
    let reviewed = catalog
        .review_for_tests(repository.root(), feature_snapshot(&repository))
        .unwrap();
    let resolved = fixtures(&metadata);
    let report = automated_report(
        &reviewed,
        &resolved,
        automated(AcceptanceEnvironment::Headless),
    );
    let evidence = envelope_for_reviewed(&reviewed, &resolved, report, "disputed-run");

    let qualification = qualify_acceptance_report(
        &reviewed,
        &resolved,
        &evidence.envelope,
        &evidence.authority,
        TEST_REVISION,
        "evidence.ndjson",
    )
    .unwrap();

    assert_eq!(qualification.outcome(), ValidationOutcome::Disputed);
    assert_eq!(qualification.evidence.mappings().len(), 2);
    assert!(qualification.evidence.mappings().iter().all(|mapping| {
        mapping.artifact().media_type()
            == "application/vnd.acacia.acceptance.automated-evidence+ndjson"
            && mapping.artifact().content() == evidence.envelope.as_bytes()
    }));
    assert!(!qualification.qualifies_scope());
}

#[test]
fn self_consistent_rehashed_authority_fails_fresh_qualification() {
    let repository = TempRepository::new();
    let scenario = TestAuthorityScenario::HeadlessA;
    let metadata = vec![super::test_support::scenario(&repository, scenario)];
    let trusted = approved_catalog(&repository)
        .review_for_tests(repository.root(), feature_snapshot(&repository))
        .unwrap();
    let forged_catalog = approved_catalog(&repository)
        .with_test_evidence_policy(scenario, tolerance_policy(scenario, 0.25))
        .unwrap();
    let forged = forged_catalog
        .review_for_tests(repository.root(), feature_snapshot(&repository))
        .unwrap();
    let trusted_fixtures = fixtures(&metadata);
    let mut forged_fixtures = trusted_fixtures.clone();
    let forged_fixture = forged_fixtures.get_mut(scenario.id()).unwrap();
    forged_fixture.files[0].contents = b"[project]\nname = \"forged\"\n".to_vec();
    forged_fixture.files[0].byte_length = forged_fixture.files[0].contents.len() as u64;
    forged_fixture.files[0].content_digest =
        EvidenceDigest::from_bytes(&forged_fixture.files[0].contents);
    forged_fixture.content_digest = fixture_content_digest(&forged_fixture.files);
    let report = automated_report_with_catalog_digest(
        &forged,
        &forged_fixtures,
        automated(AcceptanceEnvironment::Headless),
        trusted.catalog_digest().clone(),
    );
    let evidence =
        envelope_for_reviewed(&trusted, &trusted_fixtures, report, "forged-authority-run");
    crate::AutomatedEvidenceEnvelope::parse(evidence.envelope.as_bytes())
        .expect("the forged document is internally canonical and self-consistent");

    let error = qualify_acceptance_report(
        &trusted,
        &trusted_fixtures,
        &evidence.envelope,
        &evidence.authority,
        TEST_REVISION,
        "evidence.ndjson",
    )
    .unwrap_err()
    .to_string();

    assert!(
        error.contains("differs from the current reviewed authority"),
        "{error}"
    );
}

#[test]
fn self_consistent_rehashed_metadata_fails_fresh_qualification() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let reviewed = reviewed_corpus(&repository);
    let resolved = fixtures(&metadata);
    let report = automated_report(
        &reviewed,
        &resolved,
        automated(AcceptanceEnvironment::Headless),
    );
    let evidence = envelope_for_reviewed(&reviewed, &resolved, report, "forged-metadata-run");
    let (forged_envelope, forged_authority) = evidence
        .envelope
        .forge_requirement_for_qualification_test(
            RequirementId::parse("runtime.qualification.forged-metadata").unwrap(),
        )
        .unwrap();
    crate::AutomatedEvidenceEnvelope::parse(forged_envelope.as_bytes())
        .expect("the forged metadata document is internally canonical and rehashed");

    let error = qualify_acceptance_report(
        &reviewed,
        &resolved,
        &forged_envelope,
        &forged_authority,
        TEST_REVISION,
        "evidence.ndjson",
    )
    .unwrap_err()
    .to_string();

    assert!(
        error.contains("differs from the reviewed feature corpus"),
        "{error}"
    );
}

#[test]
fn self_consistent_rehashed_fixture_fails_exact_byte_comparison() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let reviewed = reviewed_corpus(&repository);
    let trusted_fixtures = fixtures(&metadata);
    let mut forged_fixtures = trusted_fixtures.clone();
    let forged = forged_fixtures
        .get_mut(TestAuthorityScenario::HeadlessA.id())
        .unwrap();
    forged.files[0].contents = b"[project]\nname = \"forged\"\n".to_vec();
    forged.files[0].byte_length = forged.files[0].contents.len() as u64;
    forged.files[0].content_digest = EvidenceDigest::from_bytes(&forged.files[0].contents);
    forged.content_digest = fixture_content_digest(&forged.files);
    let report = automated_report(
        &reviewed,
        &forged_fixtures,
        automated(AcceptanceEnvironment::Headless),
    );
    let evidence =
        envelope_for_reviewed(&reviewed, &trusted_fixtures, report, "forged-fixture-run");
    crate::AutomatedEvidenceEnvelope::parse(evidence.envelope.as_bytes())
        .expect("the forged fixture document is internally canonical and rehashed");

    let error = qualify_acceptance_report(
        &reviewed,
        &trusted_fixtures,
        &evidence.envelope,
        &evidence.authority,
        TEST_REVISION,
        "evidence.ndjson",
    )
    .unwrap_err()
    .to_string();

    assert!(
        error.contains("differs from resolved fixture bytes"),
        "{error}"
    );
}

#[test]
fn canonical_evidence_rejects_a_different_original_run_identity() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let reviewed = reviewed_corpus(&repository);
    let resolved = fixtures(&metadata);
    let report = automated_report(
        &reviewed,
        &resolved,
        automated(AcceptanceEnvironment::Headless),
    );
    let evidence = envelope_for_reviewed(&reviewed, &resolved, report, "retained-run");
    let retained = evidence.authority.run();
    let other_run = acacia_validation::RunIdentity::new(
        "different-run",
        retained.subject_digest().clone(),
        retained.executor(),
        retained.environment(),
        retained.provenance().clone(),
    )
    .unwrap();
    let other_authority =
        crate::AutomatedRunAuthority::new(evidence.authority.subject().clone(), other_run);

    let error = qualify_acceptance_report(
        &reviewed,
        &resolved,
        &evidence.envelope,
        &other_authority,
        TEST_REVISION,
        "evidence.ndjson",
    )
    .unwrap_err()
    .to_string();

    assert!(error.contains("independently retained original"), "{error}");
}

#[test]
fn run_provenance_must_bind_the_exact_canonical_payload_digest() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let reviewed = reviewed_corpus(&repository);
    let resolved = fixtures(&metadata);
    let target = automated(AcceptanceEnvironment::Headless);
    let report = automated_report(&reviewed, &resolved, target);
    let fixture_digest = crate::fixture_inventory_digest(&resolved).unwrap();
    let subject = crate::AutomatedRunSubject::new(
        target,
        EvidenceDigest::from_bytes(b"acceptance test executable"),
        reviewed.digest().clone(),
        fixture_digest.clone(),
        TEST_REVISION,
    );
    let payload =
        crate::AutomatedEvidenceEnvelope::canonical_payload_digest(&report, &subject).unwrap();
    let formal_catalog =
        super::acceptance_catalog_digest(&reviewed, TEST_REVISION, target).unwrap();
    let run = acacia_validation::RunIdentity::new(
        "stale-log-run",
        payload.clone(),
        "acacia-acceptance test",
        target.environment().as_str(),
        exact_run_provenance(
            formal_catalog,
            fixture_digest,
            EvidenceDigest::from_bytes(b"stale payload"),
        ),
    )
    .unwrap();
    let authority = crate::AutomatedRunAuthority::new(subject.clone(), run.clone());
    let envelope = crate::AutomatedEvidenceEnvelope::new(report, run, subject).unwrap();

    let error = qualify_acceptance_report(
        &reviewed,
        &resolved,
        &envelope,
        &authority,
        TEST_REVISION,
        "evidence.ndjson",
    )
    .unwrap_err()
    .to_string();

    assert!(error.contains("exact payload digest"), "{error}");
}

#[test]
fn run_failures_override_outcome_without_rewriting_scenario_assessment() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let reviewed = reviewed_corpus(&repository);
    let resolved = fixtures(&metadata);
    let mut report = automated_report(
        &reviewed,
        &resolved,
        automated(AcceptanceEnvironment::Headless),
    );
    report
        .record_run_failure(
            "qualification.test-run-failure",
            "the runner failed after collecting complete scenario evidence",
        )
        .unwrap();
    let evidence = envelope_for_reviewed(&reviewed, &resolved, report, "failed-run");

    let qualification = qualify_acceptance_report(
        &reviewed,
        &resolved,
        &evidence.envelope,
        &evidence.authority,
        TEST_REVISION,
        "evidence.ndjson",
    )
    .unwrap();

    assert_eq!(
        qualification.assessment.outcome(),
        ValidationOutcome::Passed
    );
    assert_eq!(qualification.outcome(), ValidationOutcome::Failed);
    assert!(!qualification.qualifies_scope());
}

#[test]
fn legacy_tsv_is_not_an_automated_evidence_format() {
    let legacy = b"acacia-acceptance-evidence\tschema=legacy-tsv\n";
    assert!(crate::AutomatedEvidenceEnvelope::parse(legacy).is_err());
}

#[test]
fn missing_fixture_identity_fails_before_assessment() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let error = qualify(&repository, &metadata, &BTreeMap::new()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("fixture identity inventory differs from explicit reviewed bindings")
    );
}

#[test]
fn extra_fixture_identity_fails_before_assessment() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let mut expected_fixtures = fixtures(&metadata);
    expected_fixtures.insert("fixture-extra-001".to_owned(), fixture("fixture-extra-001"));

    let error = qualify(&repository, &metadata, &expected_fixtures).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("fixture identity inventory differs from explicit reviewed bindings")
    );
}

fn tolerance_policy(scenario: TestAuthorityScenario, tolerance: f64) -> ScenarioEvidencePolicy {
    tolerance_policy_with_bindings(scenario, tolerance, Vec::new())
}

fn tolerance_policy_with_bindings(
    scenario: TestAuthorityScenario,
    tolerance: f64,
    negative_control_bindings: Vec<ScenarioNegativeControlBinding>,
) -> ScenarioEvidencePolicy {
    let observation_id = ObservationId::parse("scenario.result").unwrap();
    ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse(format!("acceptance.{}", scenario.id())).unwrap(),
        scenario.oracle_id(),
        vec![observation_id.clone()],
        ObservationSetContract::new(vec![
            ObservationContract::new(
                observation_id,
                ObservationRequirement::Required,
                ObservationUnit::WorldUnits,
                ObservationExpectation::WithinAbsolute {
                    expected: ObservationValue::from_f64(10.0),
                    tolerance: ObservationValue::from_f64(tolerance),
                },
                ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(
                    scenario.source().as_bytes(),
                )),
            )
            .unwrap(),
        ])
        .unwrap(),
        negative_control_bindings,
    )
    .unwrap()
}
