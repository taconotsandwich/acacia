use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, MutationId, NegativeControl, NegativeControlId,
    OracleIndependence, ValidationOutcome,
};

use super::{
    catalog_from_metadata,
    test_support::{
        approved_catalog, automated, feature_snapshot, fixture, fixtures, qualify, report,
        scenario, scenario_evidence, TempRepository, TEST_REVISION,
    },
    TrustedRepository,
};
use crate::{
    contract::{ScenarioEvidencePolicy, ScenarioNegativeControlBinding, TestAuthorityScenario},
    fixture::fixture_content_digest,
    AcceptanceEnvironment, EvidenceReport, ExpectedValueAuthority, ObservationContract,
    ObservationExpectation, ObservationId, ObservationRequirement, ObservationSetContract,
    ObservationUnit, ObservationValue, ScenarioReviewStatus,
};

#[test]
fn complete_selected_suite_qualifies_its_exact_scope() {
    let repository = TempRepository::new();
    let metadata = vec![
        scenario(&repository, TestAuthorityScenario::HeadlessA),
        scenario(&repository, TestAuthorityScenario::HeadlessB),
    ];
    let qualification = qualify(
        &repository,
        &metadata,
        &fixtures(&metadata),
        report(metadata.iter().map(scenario_evidence).collect()),
    )
    .unwrap();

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
    let report = report(vec![scenario_evidence(&deterministic)]);

    let qualification = qualify(&repository, &metadata, &fixtures(&metadata), report).unwrap();
    assert_eq!(
        qualification.target,
        automated(AcceptanceEnvironment::Headless)
    );
    assert_eq!(qualification.catalog.requirements.len(), 1);
    assert_eq!(
        qualification.catalog.requirements[0].id,
        deterministic.requirement_id
    );
    assert!(qualification
        .assessment
        .requirements
        .iter()
        .all(|assessment| assessment.requirement_id != manual.requirement_id));
    assert_eq!(
        qualification.assessment.outcome(),
        ValidationOutcome::Passed
    );
    assert!(qualification.qualifies_scope());
}

#[test]
fn incomplete_selected_inventory_is_rejected_before_assessment() {
    let repository = TempRepository::new();
    let selected = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let omitted = scenario(&repository, TestAuthorityScenario::HeadlessB);
    let metadata = vec![selected.clone(), omitted.clone()];
    let report = report(vec![scenario_evidence(&selected)]);

    let error = qualify(&repository, &metadata, &fixtures(&metadata), report)
        .unwrap_err()
        .to_string();

    assert!(error.contains("does not exactly match"), "{error}");
    assert!(error.contains(omitted.scenario_id.as_str()), "{error}");
    assert!(error.contains("missing="), "{error}");
}

#[test]
fn report_metadata_drift_fails_before_assessment() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let mut evidence = scenario_evidence(&metadata[0]);
    evidence.oracle_independence = OracleIndependence::ImplementationCoupled;
    let report = report(vec![evidence]);

    let error = qualify(&repository, &metadata, &fixtures(&metadata), report).unwrap_err();
    assert!(error
        .to_string()
        .contains("differs from validated feature metadata"));
}

#[test]
fn report_execution_scope_cannot_relabel_a_scenario_partition() {
    let repository = TempRepository::new();
    let headless = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let gpu = scenario(&repository, TestAuthorityScenario::Gpu);
    let metadata = vec![headless.clone(), gpu.clone()];
    let mut relabeled = scenario_evidence(&headless);
    relabeled.environment = AcceptanceEnvironment::Gpu;
    let report = EvidenceReport::new(
        automated(AcceptanceEnvironment::Gpu),
        vec![relabeled, scenario_evidence(&gpu)],
    )
    .unwrap();

    let error = qualify(&repository, &metadata, &fixtures(&metadata), report)
        .unwrap_err()
        .to_string();
    assert!(error.contains("does not exactly match"), "{error}");
    assert!(error.contains("unexpected="), "{error}");
    assert!(error.contains(headless.scenario_id.as_str()), "{error}");
}

#[test]
fn report_fixture_digest_drift_fails_before_assessment() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let expected_fixtures = fixtures(&metadata);
    let mut evidence = scenario_evidence(&metadata[0]);
    evidence.fixture.files[0].contents = b"[project]\nname = \"mutated\"\n".to_vec();
    evidence.fixture.files[0].byte_length = evidence.fixture.files[0].contents.len() as u64;
    evidence.fixture.files[0].content_digest =
        EvidenceDigest::from_bytes(&evidence.fixture.files[0].contents);
    evidence.fixture.content_digest = fixture_content_digest(&evidence.fixture.files);
    let report = report(vec![evidence]);

    let error = qualify(&repository, &metadata, &expected_fixtures, report).unwrap_err();
    assert!(error
        .to_string()
        .contains("differs from resolved fixture identity"));
}

#[test]
fn missing_fixture_identity_fails_before_assessment() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let report = report(vec![scenario_evidence(&metadata[0])]);

    let error = qualify(&repository, &metadata, &BTreeMap::new(), report).unwrap_err();
    assert!(error
        .to_string()
        .contains("resolved fixture identities do not exactly cover"));
}

#[test]
fn extra_fixture_identity_fails_before_assessment() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(&repository, TestAuthorityScenario::HeadlessA)];
    let report = report(vec![scenario_evidence(&metadata[0])]);
    let mut expected_fixtures = fixtures(&metadata);
    expected_fixtures.insert("fixture-extra-001".to_owned(), fixture("fixture-extra-001"));

    let error = qualify(&repository, &metadata, &expected_fixtures, report).unwrap_err();
    assert!(error
        .to_string()
        .contains("resolved fixture identities do not exactly cover"));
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
        ObservationSetContract::new(vec![ObservationContract::new(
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
        .unwrap()])
        .unwrap(),
        negative_control_bindings,
    )
    .unwrap()
}
