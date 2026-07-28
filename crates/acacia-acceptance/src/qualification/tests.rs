use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_validation::{
    EvidenceDigest, OracleClass, OracleIndependence, RequirementCriticality, RequirementId,
    RunIdentity, ValidationOutcome,
};

use super::*;
use crate::{
    contract::criticality_tag, evidence::test_run_provenance, fixture::fixture_content_digest,
};
use crate::{
    AcceptanceEnvironment, AutomatedRunSubject, ExecutionClass, FixtureFileIdentity,
    FixtureIdentity, FixtureSourceKind,
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) struct TempRepository {
    root: PathBuf,
}

impl TempRepository {
    pub(super) fn new() -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "acacia-acceptance-qualification-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(root.join(INVENTORY_DOCUMENT)).unwrap();
        let root = fs::canonicalize(root).unwrap();
        Self { root }
    }

    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    fn scenario_source(
        &self,
        id: &str,
        scenario_name: &str,
        execution_class: ExecutionClass,
        criticality: RequirementCriticality,
    ) -> PathBuf {
        let (oracle, independence) = if execution_class == ExecutionClass::Manual {
            ("human-review", "independent-human-judgment")
        } else {
            ("metamorphic", "independently-derived")
        };
        let environment = if execution_class == ExecutionClass::Gpu {
            "gpu"
        } else {
            "headless"
        };
        let relative = Path::new(INVENTORY_DOCUMENT).join(format!("{id}.feature"));
        fs::write(
            self.root.join(&relative),
            format!(
                "Feature: Qualification fixture\n\n  @scenario:{id} \
                 @requirement:runtime.qualification.{id} \
                 @criticality:{} @oracle:{oracle} \
                 @independence:{independence} @environment:{environment} @{}\n  \
                 Scenario: {scenario_name}\n    Given prepared\n    When exercised\n    Then observed\n",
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

pub(super) fn scenario(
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
    let (oracle_class, oracle_independence) = if execution_class == ExecutionClass::Manual {
        (
            OracleClass::HumanReview,
            OracleIndependence::IndependentHumanJudgment,
        )
    } else {
        (
            OracleClass::Metamorphic,
            OracleIndependence::IndependentlyDerived,
        )
    };
    let environment = if execution_class == ExecutionClass::Gpu {
        AcceptanceEnvironment::Gpu
    } else {
        AcceptanceEnvironment::Headless
    };
    ScenarioMetadata {
        source_path: repository.scenario_source(id, &scenario_name, execution_class, criticality),
        source_line: 4,
        feature: "Qualification fixture".to_owned(),
        scenario: scenario_name,
        scenario_id: id.to_owned(),
        requirement_id: RequirementId::parse(format!("runtime.qualification.{id}")).unwrap(),
        criticality,
        oracle_class,
        oracle_independence,
        environment,
        execution_class,
    }
}

pub(super) fn scenario_evidence(metadata: &ScenarioMetadata) -> ScenarioEvidence {
    ScenarioEvidence {
        scenario_id: metadata.scenario_id.clone(),
        requirement_id: metadata.requirement_id.clone(),
        criticality: metadata.criticality,
        oracle_class: metadata.oracle_class,
        oracle_independence: metadata.oracle_independence,
        environment: metadata.environment,
        execution_class: metadata.execution_class,
        fixture: fixture(&metadata.scenario_id),
        outcome: ValidationOutcome::Passed,
        duration_ms: 1,
        reason: "qualified fixture observation".to_owned(),
    }
}

fn fixture(scenario_id: &str) -> FixtureIdentity {
    let contents = format!("[project]\nname = \"{scenario_id}\"\n");
    let files = vec![FixtureFileIdentity {
        relative_path: "acacia.toml".to_owned(),
        permission_mode: 0o644,
        byte_length: contents.len() as u64,
        content_digest: EvidenceDigest::from_bytes(contents.as_bytes()),
        contents: contents.into_bytes(),
    }];
    FixtureIdentity {
        name: format!("fixture-{scenario_id}"),
        source_kind: FixtureSourceKind::Local,
        source_path: PathBuf::from(format!("/fixtures/fixture-{scenario_id}")),
        content_digest: fixture_content_digest(&files),
        files,
    }
}

pub(super) fn fixtures(metadata: &[ScenarioMetadata]) -> BTreeMap<String, FixtureIdentity> {
    metadata
        .iter()
        .map(|scenario| (scenario.scenario_id.clone(), fixture(&scenario.scenario_id)))
        .collect()
}

pub(super) fn run_provenance(
    repository: &TempRepository,
    metadata: &[ScenarioMetadata],
    execution_class: ExecutionClass,
) -> acacia_validation::RunProvenance {
    let catalog_digest = (|| {
        let repository = TrustedRepository::open(repository.root())?;
        let selected = metadata
            .iter()
            .filter(|scenario| scenario.execution_class == execution_class)
            .cloned()
            .collect::<Vec<_>>();
        catalog_from_metadata(&repository, &selected, TEST_REVISION, Some(execution_class))?
            .digest()
            .map_err(AcceptanceQualificationError::Catalog)
    })()
    .unwrap_or_else(|_| EvidenceDigest::from_bytes(b"invalid acceptance test catalog"));
    test_run_provenance(catalog_digest)
}

pub(super) const TEST_REVISION: &str = "test-revision";

pub(super) fn envelope(
    repository: &TempRepository,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    report: EvidenceReport,
    invocation: &str,
) -> AutomatedEvidenceEnvelope {
    let feature_digest = crate::load_features(repository.root().join(INVENTORY_DOCUMENT))
        .and_then(|features| crate::identify_feature_files(&features))
        .and_then(|identities| crate::feature_corpus_digest(&identities))
        .unwrap_or_else(|_| EvidenceDigest::from_bytes(b"invalid feature inventory"));
    let fixture_digest = crate::fixture_inventory_digest(fixtures)
        .unwrap_or_else(|_| EvidenceDigest::from_bytes(b"invalid empty fixture inventory"));
    let subject = AutomatedRunSubject::new(
        report.execution_class(),
        EvidenceDigest::from_bytes(b"acceptance test executable"),
        feature_digest,
        fixture_digest,
        TEST_REVISION,
    );
    let environment = report
        .scenarios()
        .first()
        .expect("qualification test reports contain evidence")
        .environment
        .as_str();
    let provenance = run_provenance(repository, metadata, report.execution_class());
    let run = RunIdentity::new(
        invocation,
        subject.digest(),
        "acacia-acceptance test",
        environment,
        provenance,
    )
    .unwrap();
    AutomatedEvidenceEnvelope::new(report, run, subject).unwrap()
}

pub(super) fn report(scenarios: Vec<ScenarioEvidence>) -> EvidenceReport {
    let execution_class = scenarios
        .first()
        .expect("test evidence report must not be empty")
        .execution_class;
    EvidenceReport::new(execution_class, scenarios).unwrap()
}

fn qualify(
    repository: &TempRepository,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    report: EvidenceReport,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
    let envelope = envelope(
        repository,
        metadata,
        fixtures,
        report,
        "acceptance-qualification-test",
    );
    qualify_acceptance_report(
        repository.root(),
        metadata,
        fixtures,
        &envelope,
        TEST_REVISION,
        "evidence.tsv",
    )
}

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
    let report = report(vec![scenario_evidence(&selected)]);

    let error = qualify(
        &repository,
        std::slice::from_ref(&selected),
        &fixtures(std::slice::from_ref(&selected)),
        report,
    )
    .unwrap_err();

    let display = error.to_string();
    assert!(display.contains("does not exactly cover trusted feature inventory"));
    assert!(display.contains("omitted-file-001"));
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

#[test]
fn sources_outside_the_authoritative_repository_are_rejected() {
    let repository = TempRepository::new();
    let _trusted = scenario(&repository, "external-001", ExecutionClass::Deterministic);
    let external = TempRepository::new();
    let mut metadata = scenario(&external, "external-001", ExecutionClass::Deterministic);
    metadata.source_path = external.root().join(&metadata.source_path);
    let report = report(vec![scenario_evidence(&metadata)]);

    let error = qualify(
        &repository,
        std::slice::from_ref(&metadata),
        &fixtures(std::slice::from_ref(&metadata)),
        report,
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
    let report = report(vec![scenario_evidence(&metadata)]);

    let error = qualify(
        &repository,
        std::slice::from_ref(&metadata),
        &fixtures(std::slice::from_ref(&metadata)),
        report,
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
    let report = report(vec![scenario_evidence(&metadata)]);

    let error = qualify(
        &repository,
        std::slice::from_ref(&metadata),
        &fixtures(std::slice::from_ref(&metadata)),
        report,
    )
    .unwrap_err();

    assert!(error.to_string().contains("missing.feature"));
}

#[test]
fn a_mismatched_source_line_is_rejected() {
    let repository = TempRepository::new();
    let mut metadata = scenario(&repository, "wrong-line-001", ExecutionClass::Deterministic);
    metadata.source_line = 1;
    let report = report(vec![scenario_evidence(&metadata)]);

    let error = qualify(
        &repository,
        std::slice::from_ref(&metadata),
        &fixtures(std::slice::from_ref(&metadata)),
        report,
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
    let report = report(vec![scenario_evidence(&metadata)]);

    let error = qualify(
        &repository,
        std::slice::from_ref(&metadata),
        &fixtures(std::slice::from_ref(&metadata)),
        report,
    )
    .unwrap_err();

    assert!(error.to_string().contains("symbolic link"));
}
