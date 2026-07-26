use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_validation::{
    EvidenceDigest, OracleClass, OracleIndependence, RequirementCriticality, RequirementId,
    RunIdentity, ValidationOutcome,
};

use super::*;
use crate::contract::criticality_tag;
use crate::{AcceptanceEnvironment, ExecutionClass};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TempRepository {
    root: PathBuf,
}

impl TempRepository {
    fn new() -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "acacia-acceptance-qualification-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(root.join(INVENTORY_DOCUMENT)).unwrap();
        let root = fs::canonicalize(root).unwrap();
        Self { root }
    }

    fn root(&self) -> &Path {
        &self.root
    }

    fn scenario_source(
        &self,
        id: &str,
        scenario_name: &str,
        execution_class: ExecutionClass,
        criticality: RequirementCriticality,
    ) -> PathBuf {
        let relative = Path::new(INVENTORY_DOCUMENT).join(format!("{id}.feature"));
        fs::write(
            self.root.join(&relative),
            format!(
                "Feature: Qualification fixture\n\n  @scenario:{id} \
                 @requirement:runtime.qualification.{id} \
                 @criticality:{} @oracle:metamorphic \
                 @independence:independently-derived @environment:headless @{}\n  \
                 Scenario: {scenario_name}\n    Then observed\n",
                criticality_tag(criticality),
                execution_class.tag()
            ),
        )
        .unwrap();
        relative
    }
}

impl Drop for TempRepository {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn scenario(
    repository: &TempRepository,
    id: &str,
    execution_class: ExecutionClass,
) -> ScenarioMetadata {
    scenario_with_criticality(
        repository,
        id,
        execution_class,
        RequirementCriticality::Required,
    )
}

fn scenario_with_criticality(
    repository: &TempRepository,
    id: &str,
    execution_class: ExecutionClass,
    criticality: RequirementCriticality,
) -> ScenarioMetadata {
    let scenario_name = format!("Scenario {id}");
    ScenarioMetadata {
        source_path: repository.scenario_source(id, &scenario_name, execution_class, criticality),
        source_line: 4,
        feature: "Qualification fixture".to_owned(),
        scenario: scenario_name,
        scenario_id: id.to_owned(),
        requirement_id: RequirementId::parse(format!("runtime.qualification.{id}")).unwrap(),
        criticality,
        oracle_class: OracleClass::Metamorphic,
        oracle_independence: OracleIndependence::IndependentlyDerived,
        environment: AcceptanceEnvironment::Headless,
        execution_class,
    }
}

fn scenario_evidence(metadata: &ScenarioMetadata) -> ScenarioEvidence {
    ScenarioEvidence {
        scenario_id: metadata.scenario_id.clone(),
        requirement_id: metadata.requirement_id.clone(),
        criticality: metadata.criticality,
        oracle_class: metadata.oracle_class,
        oracle_independence: metadata.oracle_independence,
        environment: metadata.environment,
        execution_class: metadata.execution_class,
        outcome: ValidationOutcome::Passed,
        duration_ms: 1,
        reason: "qualified fixture observation".to_owned(),
    }
}

fn run() -> RunIdentity {
    RunIdentity::new(
        "acceptance-qualification-test",
        EvidenceDigest::from_bytes(b"subject"),
        "acacia-acceptance test",
        "headless deterministic",
    )
    .unwrap()
}

#[test]
fn complete_selected_suite_qualifies_its_exact_scope() {
    let repository = TempRepository::new();
    let metadata = vec![
        scenario(&repository, "first-001", ExecutionClass::Deterministic),
        scenario(&repository, "second-001", ExecutionClass::Deterministic),
    ];
    let report = EvidenceReport::new(metadata.iter().map(scenario_evidence).collect()).unwrap();

    let qualification = qualify_acceptance_report(
        repository.root(),
        &metadata,
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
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
    assert!(source.document.starts_with(INVENTORY_DOCUMENT));
    assert!(source.locator.contains("line 4: scenario"));
}

#[test]
fn trusted_feature_inventory_cannot_be_reduced_by_the_runner_input() {
    let repository = TempRepository::new();
    let selected = scenario(
        &repository,
        "selected-file-001",
        ExecutionClass::Deterministic,
    );
    let _omitted = scenario(
        &repository,
        "omitted-file-001",
        ExecutionClass::Deterministic,
    );
    let report = EvidenceReport::new(vec![scenario_evidence(&selected)]).unwrap();

    let error = qualify_acceptance_report(
        repository.root(),
        &[selected],
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
    )
    .unwrap_err();

    let display = error.to_string();
    assert!(display.contains("does not exactly cover trusted feature inventory"));
    assert!(display.contains("omitted-file-001"));
}

#[test]
fn unselected_scenarios_are_not_laundered_into_a_complete_pass() {
    let repository = TempRepository::new();
    let deterministic = scenario(&repository, "selected-001", ExecutionClass::Deterministic);
    let manual = scenario(&repository, "manual-001", ExecutionClass::Manual);
    let metadata = vec![deterministic.clone(), manual.clone()];
    let report = EvidenceReport::new(vec![scenario_evidence(&deterministic)]).unwrap();

    let qualification = qualify_acceptance_report(
        repository.root(),
        &metadata,
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
    )
    .unwrap();
    let manual_assessment = qualification
        .assessment
        .requirements
        .iter()
        .find(|assessment| assessment.requirement_id == manual.requirement_id)
        .unwrap();

    assert_eq!(manual_assessment.outcome, ValidationOutcome::ManualRequired);
    assert!(!qualification.qualifies_scope());
}

#[test]
fn filtered_deterministic_scenarios_are_reported_not_run() {
    let repository = TempRepository::new();
    let selected = scenario(&repository, "selected-001", ExecutionClass::Deterministic);
    let omitted = scenario(&repository, "omitted-001", ExecutionClass::Deterministic);
    let metadata = vec![selected.clone(), omitted.clone()];
    let report = EvidenceReport::new(vec![scenario_evidence(&selected)]).unwrap();

    let qualification = qualify_acceptance_report(
        repository.root(),
        &metadata,
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
    )
    .unwrap();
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
    let report = EvidenceReport::new(vec![evidence]).unwrap();

    let error = qualify_acceptance_report(
        repository.root(),
        &metadata,
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
    )
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("differs from validated feature metadata"));
}

#[test]
fn critical_scenarios_cannot_qualify_without_a_negative_control() {
    let repository = TempRepository::new();
    let critical = scenario_with_criticality(
        &repository,
        "critical-001",
        ExecutionClass::Deterministic,
        RequirementCriticality::Critical,
    );
    let report = EvidenceReport::new(vec![scenario_evidence(&critical)]).unwrap();

    let error = qualify_acceptance_report(
        repository.root(),
        &[critical],
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
    )
    .unwrap_err();
    let AcceptanceQualificationError::Catalog(error) = error else {
        panic!("critical control omission should be a catalog error");
    };
    assert!(error.issues().iter().any(|issue| matches!(
        issue,
        acacia_validation::CatalogIssue::CriticalRequirementLacksNegativeControl { .. }
    )));
}

#[test]
fn sources_outside_the_authoritative_repository_are_rejected() {
    let repository = TempRepository::new();
    let external = TempRepository::new();
    let mut metadata = scenario(&external, "external-001", ExecutionClass::Deterministic);
    metadata.source_path = external.root().join(&metadata.source_path);
    let report = EvidenceReport::new(vec![scenario_evidence(&metadata)]).unwrap();

    let error = qualify_acceptance_report(
        repository.root(),
        &[metadata],
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
    )
    .unwrap_err();

    assert!(error
        .to_string()
        .contains("outside authoritative repository"));
}

#[test]
fn repository_files_outside_the_feature_inventory_are_rejected() {
    let repository = TempRepository::new();
    let mut metadata = scenario(
        &repository,
        "wrong-inventory-001",
        ExecutionClass::Deterministic,
    );
    let inventory_source = repository.root().join(&metadata.source_path);
    metadata.source_path = PathBuf::from("wrong-inventory.feature");
    fs::copy(
        inventory_source,
        repository.root().join(&metadata.source_path),
    )
    .unwrap();
    let report = EvidenceReport::new(vec![scenario_evidence(&metadata)]).unwrap();

    let error = qualify_acceptance_report(
        repository.root(),
        &[metadata],
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
    )
    .unwrap_err();

    assert!(error
        .to_string()
        .contains("outside trusted feature inventory"));
}

#[test]
fn unresolvable_scenario_sources_are_rejected() {
    let repository = TempRepository::new();
    let mut metadata = scenario(
        &repository,
        "missing-source-001",
        ExecutionClass::Deterministic,
    );
    metadata.source_path = PathBuf::from(INVENTORY_DOCUMENT).join("missing.feature");
    let report = EvidenceReport::new(vec![scenario_evidence(&metadata)]).unwrap();

    let error = qualify_acceptance_report(
        repository.root(),
        &[metadata],
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
    )
    .unwrap_err();

    assert!(error.to_string().contains("missing.feature"));
}

#[test]
fn a_mismatched_source_line_is_rejected() {
    let repository = TempRepository::new();
    let mut metadata = scenario(&repository, "wrong-line-001", ExecutionClass::Deterministic);
    metadata.source_line = 1;
    let report = EvidenceReport::new(vec![scenario_evidence(&metadata)]).unwrap();

    let error = qualify_acceptance_report(
        repository.root(),
        &[metadata],
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
    )
    .unwrap_err();

    assert!(error
        .to_string()
        .contains("does not match validated Gherkin metadata"));
}

#[cfg(unix)]
#[test]
fn symlinked_scenario_sources_are_rejected() {
    use std::os::unix::fs::symlink;

    let repository = TempRepository::new();
    let mut metadata = scenario(
        &repository,
        "symlink-source-001",
        ExecutionClass::Deterministic,
    );
    let source = repository.root().join(&metadata.source_path);
    let link = Path::new(INVENTORY_DOCUMENT).join("symlink.feature");
    symlink(source, repository.root().join(&link)).unwrap();
    metadata.source_path = link;
    let report = EvidenceReport::new(vec![scenario_evidence(&metadata)]).unwrap();

    let error = qualify_acceptance_report(
        repository.root(),
        &[metadata],
        &report,
        run(),
        "test-revision",
        "evidence.tsv",
    )
    .unwrap_err();

    assert!(error.to_string().contains("symlink component"));
}
