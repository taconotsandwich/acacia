use std::collections::BTreeMap;

use acacia_validation::{EvidenceDigest, RunIdentity, ValidationOutcome};

use super::{
    report_mapping::{evidence_from_report, EvidenceArtifactTemplate},
    test_support::{fixture, report, scenario_evidence},
};
use crate::{
    contract::TestAuthorityScenario, evidence::test_run_provenance, ScenarioCaseId,
    ScenarioCaseMetadata, ScenarioCatalog, ScenarioMetadata, ScenarioReviewStatus,
};

fn outline_metadata() -> ScenarioMetadata {
    let mut metadata = TestAuthorityScenario::HeadlessA.metadata();
    metadata.cases = vec![
        ScenarioCaseMetadata::reviewed(ScenarioCaseId::parse("first-case").unwrap(), 1).unwrap(),
        ScenarioCaseMetadata::reviewed(ScenarioCaseId::parse("second-case").unwrap(), 2).unwrap(),
    ];
    metadata
}

fn catalog() -> ScenarioCatalog {
    ScenarioCatalog::from_test_authority(&[(
        TestAuthorityScenario::HeadlessA,
        ScenarioReviewStatus::Approved,
    )])
    .unwrap()
}

fn run() -> RunIdentity {
    RunIdentity::new(
        "outline-report-mapping",
        EvidenceDigest::from_bytes(b"outline report subject"),
        "acacia-acceptance test",
        "headless",
        test_run_provenance(EvidenceDigest::from_bytes(b"outline report catalog")),
    )
    .unwrap()
}

fn artifact_template() -> EvidenceArtifactTemplate<'static> {
    EvidenceArtifactTemplate {
        locator: "evidence.tsv",
        media_type: "text/tab-separated-values",
        content: b"outline evidence".to_vec(),
        append_scenario_locator: true,
    }
}

fn fixtures(metadata: &ScenarioMetadata) -> BTreeMap<String, crate::FixtureIdentity> {
    BTreeMap::from([(
        metadata.scenario_id.to_string(),
        fixture(metadata.scenario_id.as_str()),
    )])
}

fn outline_rows(
    metadata: &ScenarioMetadata,
    first: ValidationOutcome,
    second: ValidationOutcome,
) -> Vec<crate::ScenarioEvidence> {
    ["first-case", "second-case"]
        .into_iter()
        .zip([first, second])
        .map(|(case_id, outcome)| {
            let mut row = scenario_evidence(metadata);
            row.case_id = Some(ScenarioCaseId::parse(case_id).unwrap());
            row.outcome = outcome;
            row
        })
        .collect()
}

fn map_outline(
    metadata: &ScenarioMetadata,
    rows: Vec<crate::ScenarioEvidence>,
) -> Result<acacia_validation::EvidenceBundle, super::AcceptanceQualificationError> {
    evidence_from_report(
        &catalog(),
        std::slice::from_ref(metadata),
        &fixtures(metadata),
        &report(rows),
        run(),
        artifact_template(),
    )
}

#[test]
fn exact_outline_rows_form_one_mapping_with_composite_targets() {
    let metadata = outline_metadata();
    let bundle = map_outline(
        &metadata,
        outline_rows(
            &metadata,
            ValidationOutcome::Passed,
            ValidationOutcome::Passed,
        ),
    )
    .unwrap();

    let [mapping] = bundle.mappings() else {
        panic!("one source scenario must produce one evidence mapping");
    };
    assert_eq!(mapping.targets().expected_count(), 2);
    assert_eq!(mapping.targets().observed_count(), 2);
    assert_eq!(
        mapping.targets().observed_targets(),
        [
            "authority-headless-a-001[first-case]",
            "authority-headless-a-001[second-case]"
        ]
    );
    assert_eq!(mapping.outcome(), ValidationOutcome::Passed);
}

#[test]
fn outline_outcome_aggregation_uses_failed_then_skipped_then_passed_precedence() {
    let metadata = outline_metadata();
    let skipped = map_outline(
        &metadata,
        outline_rows(
            &metadata,
            ValidationOutcome::Passed,
            ValidationOutcome::Skipped,
        ),
    )
    .unwrap();
    assert_eq!(skipped.mappings()[0].outcome(), ValidationOutcome::Skipped);

    let failed = map_outline(
        &metadata,
        outline_rows(
            &metadata,
            ValidationOutcome::Skipped,
            ValidationOutcome::Failed,
        ),
    )
    .unwrap();
    assert_eq!(failed.mappings()[0].outcome(), ValidationOutcome::Failed);
}

#[test]
fn missing_and_unexpected_outline_rows_fail_with_both_exact_sets() {
    let metadata = outline_metadata();
    let mut rows = outline_rows(
        &metadata,
        ValidationOutcome::Passed,
        ValidationOutcome::Passed,
    );
    rows.pop();
    let missing = map_outline(&metadata, rows).unwrap_err().to_string();
    assert!(
        missing.contains("missing=[\"authority-headless-a-001[second-case]\"]"),
        "{missing}"
    );
    assert!(missing.contains("unexpected=[]"), "{missing}");

    let mut rows = outline_rows(
        &metadata,
        ValidationOutcome::Passed,
        ValidationOutcome::Passed,
    );
    rows[1].case_id = Some(ScenarioCaseId::parse("unreviewed-case").unwrap());
    let unexpected = map_outline(&metadata, rows).unwrap_err().to_string();
    assert!(
        unexpected.contains("missing=[\"authority-headless-a-001[second-case]\"]"),
        "{unexpected}"
    );
    assert!(
        unexpected.contains("unexpected=[\"authority-headless-a-001[unreviewed-case]\"]"),
        "{unexpected}"
    );
}

#[test]
fn ordinary_metadata_rejects_a_case_qualified_report_row() {
    let metadata = TestAuthorityScenario::HeadlessA.metadata();
    let mut row = scenario_evidence(&metadata);
    row.case_id = Some(ScenarioCaseId::parse("unreviewed-case").unwrap());

    let error = map_outline(&metadata, vec![row]).unwrap_err().to_string();

    assert!(
        error.contains("missing=[\"authority-headless-a-001\"]"),
        "{error}"
    );
    assert!(
        error.contains("unexpected=[\"authority-headless-a-001[unreviewed-case]\"]"),
        "{error}"
    );
}

#[test]
fn one_outline_rows_metadata_or_fixture_drift_names_its_composite_identity() {
    let metadata = outline_metadata();
    let mut metadata_rows = outline_rows(
        &metadata,
        ValidationOutcome::Passed,
        ValidationOutcome::Passed,
    );
    metadata_rows[1].requirement_id =
        acacia_validation::RequirementId::parse("runtime.qualification.drift").unwrap();
    let metadata_error = map_outline(&metadata, metadata_rows)
        .unwrap_err()
        .to_string();
    assert!(
        metadata_error.contains("authority-headless-a-001[second-case]"),
        "{metadata_error}"
    );
    assert!(metadata_error.contains("metadata"), "{metadata_error}");

    let mut fixture_rows = outline_rows(
        &metadata,
        ValidationOutcome::Passed,
        ValidationOutcome::Passed,
    );
    fixture_rows[1].fixture = fixture("drifted-outline-row");
    let fixture_error = map_outline(&metadata, fixture_rows)
        .unwrap_err()
        .to_string();
    assert!(
        fixture_error.contains("authority-headless-a-001[second-case]"),
        "{fixture_error}"
    );
    assert!(fixture_error.contains("fixture"), "{fixture_error}");
}
