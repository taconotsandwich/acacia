use std::collections::BTreeMap;

use acacia_validation::{EvidenceDigest, OracleIndependence, ValidationOutcome};

use super::test_support::{
    fixture, fixtures, qualify, report, scenario, scenario_evidence, TempRepository,
};
use crate::{fixture::fixture_content_digest, EvidenceReport, ExecutionClass};

#[test]
fn complete_selected_suite_qualifies_its_exact_scope() {
    let repository = TempRepository::new();
    let metadata = vec![
        scenario(&repository, "first-001", ExecutionClass::Deterministic),
        scenario(&repository, "second-001", ExecutionClass::Deterministic),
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
    assert_eq!(
        qualification.assessment.outcome(),
        ValidationOutcome::Passed
    );
    let source = &qualification.catalog.requirements[0].sources[0];
    assert!(source.document.starts_with(super::INVENTORY_DOCUMENT));
    assert!(source.locator.contains("line 4: scenario"));
}

#[test]
fn other_execution_classes_do_not_poison_a_complete_deterministic_partition() {
    let repository = TempRepository::new();
    let deterministic = scenario(&repository, "selected-001", ExecutionClass::Deterministic);
    let manual = scenario(&repository, "manual-001", ExecutionClass::Manual);
    let metadata = vec![deterministic.clone(), manual.clone()];
    let report = report(vec![scenario_evidence(&deterministic)]);

    let qualification = qualify(&repository, &metadata, &fixtures(&metadata), report).unwrap();
    assert_eq!(qualification.execution_class, ExecutionClass::Deterministic);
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
fn filtered_deterministic_scenarios_are_reported_not_run() {
    let repository = TempRepository::new();
    let selected = scenario(&repository, "selected-001", ExecutionClass::Deterministic);
    let omitted = scenario(&repository, "omitted-001", ExecutionClass::Deterministic);
    let metadata = vec![selected.clone(), omitted.clone()];
    let report = report(vec![scenario_evidence(&selected)]);

    let qualification = qualify(&repository, &metadata, &fixtures(&metadata), report).unwrap();
    let omitted_assessment = qualification
        .assessment
        .requirements
        .iter()
        .find(|assessment| assessment.requirement_id == omitted.requirement_id)
        .unwrap();

    assert_eq!(omitted_assessment.outcome, ValidationOutcome::NotRun);
    assert_eq!(
        qualification.assessment.outcome(),
        ValidationOutcome::NotRun
    );
    assert!(!qualification.qualifies_scope());
}

#[test]
fn report_metadata_drift_fails_before_assessment() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(
        &repository,
        "drift-001",
        ExecutionClass::Deterministic,
    )];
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
    let metadata = vec![scenario(
        &repository,
        "scope-drift-001",
        ExecutionClass::Deterministic,
    )];
    let mut evidence = scenario_evidence(&metadata[0]);
    evidence.execution_class = ExecutionClass::Gpu;
    let report = EvidenceReport::new(ExecutionClass::Gpu, vec![evidence]).unwrap();

    let error = qualify(&repository, &metadata, &fixtures(&metadata), report).unwrap_err();
    assert!(error
        .to_string()
        .contains("trusted acceptance inventory contains no gpu scenarios"));
}

#[test]
fn report_fixture_digest_drift_fails_before_assessment() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(
        &repository,
        "fixture-drift-001",
        ExecutionClass::Deterministic,
    )];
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
    let metadata = vec![scenario(
        &repository,
        "fixture-omission-001",
        ExecutionClass::Deterministic,
    )];
    let report = report(vec![scenario_evidence(&metadata[0])]);

    let error = qualify(&repository, &metadata, &BTreeMap::new(), report).unwrap_err();
    assert!(error
        .to_string()
        .contains("resolved fixture identities do not exactly cover"));
}

#[test]
fn extra_fixture_identity_fails_before_assessment() {
    let repository = TempRepository::new();
    let metadata = vec![scenario(
        &repository,
        "fixture-selected-001",
        ExecutionClass::Deterministic,
    )];
    let report = report(vec![scenario_evidence(&metadata[0])]);
    let mut expected_fixtures = fixtures(&metadata);
    expected_fixtures.insert("fixture-extra-001".to_owned(), fixture("fixture-extra-001"));

    let error = qualify(&repository, &metadata, &expected_fixtures, report).unwrap_err();
    assert!(error
        .to_string()
        .contains("resolved fixture identities do not exactly cover"));
}
