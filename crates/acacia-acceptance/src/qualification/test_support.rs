use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_validation::{EvidenceDigest, RunIdentity, ValidationOutcome};

use super::{
    catalog_from_metadata, AcceptanceQualification, AcceptanceQualificationError,
    TrustedRepository, INVENTORY_DOCUMENT,
};
use crate::{
    contract::TestAuthorityScenario, evidence::test_run_provenance,
    fixture::fixture_content_digest, AcceptanceEnvironment, AutomatedEvidenceEnvelope,
    AutomatedRunSubject, AutomationMode, EvidenceReport, ExecutionPartition, ExecutionTarget,
    FeatureCorpusSnapshot, FixtureFileIdentity, FixtureIdentity, FixtureSourceKind,
    ReviewedFeatureCorpus, ScenarioCatalog, ScenarioEvidence, ScenarioMetadata,
    ScenarioReviewStatus,
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) const TEST_REVISION: &str = "test-revision";

pub(super) const fn automated(environment: AcceptanceEnvironment) -> ExecutionTarget {
    ExecutionTarget::new(AutomationMode::Automated, environment)
}

pub(super) const fn manual(environment: AcceptanceEnvironment) -> ExecutionTarget {
    ExecutionTarget::new(AutomationMode::Manual, environment)
}

pub(super) struct TempRepository {
    root: PathBuf,
    scenarios: RefCell<BTreeSet<TestAuthorityScenario>>,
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
        Self {
            root,
            scenarios: RefCell::new(BTreeSet::new()),
        }
    }

    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    fn install(&self, scenario: TestAuthorityScenario) -> ScenarioMetadata {
        assert!(
            self.scenarios.borrow_mut().insert(scenario),
            "a fixed test-authority scenario may be installed only once per repository"
        );
        let relative = scenario.relative_path();
        fs::write(self.root.join(&relative), scenario.source()).unwrap();
        scenario.metadata()
    }
}

impl Drop for TempRepository {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

pub(super) fn scenario(
    repository: &TempRepository,
    scenario: TestAuthorityScenario,
) -> ScenarioMetadata {
    repository.install(scenario)
}

pub(super) fn scenario_evidence(metadata: &ScenarioMetadata) -> ScenarioEvidence {
    ScenarioEvidence {
        scenario_id: metadata.scenario_id.to_string(),
        case_id: None,
        requirement_id: metadata.requirement_id.clone(),
        criticality: metadata.criticality,
        oracle_class: metadata.oracle_class,
        oracle_independence: metadata.oracle_independence,
        automation: metadata.automation,
        clock: metadata.clock,
        randomness: metadata.randomness,
        environment: metadata.environment,
        platform_target: metadata.platform_target,
        adapters: metadata.adapters.clone(),
        capabilities: metadata.capabilities.clone(),
        fixture: fixture(metadata.scenario_id.as_str()),
        outcome: ValidationOutcome::Passed,
        duration_ms: 1,
        reason: "qualified fixture observation".to_owned(),
    }
}

pub(super) fn fixture(scenario_id: &str) -> FixtureIdentity {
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
        .map(|scenario| {
            (
                scenario.scenario_id.to_string(),
                fixture(scenario.scenario_id.as_str()),
            )
        })
        .collect()
}

pub(super) fn approved_catalog(repository: &TempRepository) -> ScenarioCatalog {
    catalog_with_statuses(repository, &[])
}

pub(super) fn catalog_with_statuses(
    repository: &TempRepository,
    overrides: &[(TestAuthorityScenario, ScenarioReviewStatus)],
) -> ScenarioCatalog {
    let overrides = overrides.iter().copied().collect::<BTreeMap<_, _>>();
    let specs = repository
        .scenarios
        .borrow()
        .iter()
        .map(|scenario| {
            (
                *scenario,
                overrides
                    .get(scenario)
                    .copied()
                    .unwrap_or(ScenarioReviewStatus::Approved),
            )
        })
        .collect::<Vec<_>>();
    ScenarioCatalog::from_test_authority(&specs)
        .expect("fixed test authority must contain at least one unique scenario")
}

pub(super) fn feature_snapshot(repository: &TempRepository) -> FeatureCorpusSnapshot {
    FeatureCorpusSnapshot::capture(repository.root().join(INVENTORY_DOCUMENT)).unwrap()
}

pub(super) fn reviewed_corpus(repository: &TempRepository) -> ReviewedFeatureCorpus {
    approved_catalog(repository)
        .review_for_tests(repository.root(), feature_snapshot(repository))
        .expect("explicit qualification test approvals match the immutable feature snapshot")
}

pub(super) fn run_provenance(
    repository: &TempRepository,
    metadata: &[ScenarioMetadata],
    target: ExecutionTarget,
) -> acacia_validation::RunProvenance {
    let reviewed = reviewed_corpus(repository);
    let catalog_digest = (|| {
        let repository = TrustedRepository::open(&reviewed)?;
        let selected = metadata
            .iter()
            .filter(|scenario| target.matches(scenario))
            .cloned()
            .collect::<Vec<_>>();
        catalog_from_metadata(
            &repository,
            reviewed.catalog(),
            &selected,
            TEST_REVISION,
            Some(target),
        )?
        .digest()
        .map_err(AcceptanceQualificationError::Catalog)
    })()
    .unwrap_or_else(|_| EvidenceDigest::from_bytes(b"invalid acceptance test catalog"));
    test_run_provenance(catalog_digest)
}

pub(super) fn envelope(
    repository: &TempRepository,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    report: EvidenceReport,
    invocation: &str,
) -> AutomatedEvidenceEnvelope {
    let reviewed = reviewed_corpus(repository);
    envelope_for_reviewed(&reviewed, metadata, fixtures, report, invocation)
}

pub(super) fn envelope_for_reviewed(
    reviewed: &ReviewedFeatureCorpus,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    report: EvidenceReport,
    invocation: &str,
) -> AutomatedEvidenceEnvelope {
    let fixture_digest = crate::fixture_inventory_digest(fixtures)
        .unwrap_or_else(|_| EvidenceDigest::from_bytes(b"invalid empty fixture inventory"));
    let subject = AutomatedRunSubject::new(
        report.target(),
        EvidenceDigest::from_bytes(b"acceptance test executable"),
        reviewed.digest().clone(),
        fixture_digest,
        TEST_REVISION,
    );
    let repository = TrustedRepository::open(reviewed).unwrap();
    let selected = ExecutionPartition::from_reviewed(reviewed, report.target())
        .map(|partition| {
            metadata
                .iter()
                .filter(|scenario| {
                    partition
                        .scenario_ids()
                        .contains(scenario.scenario_id.as_str())
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let digest = catalog_from_metadata(
        &repository,
        reviewed.catalog(),
        &selected,
        TEST_REVISION,
        Some(report.target()),
    )
    .and_then(|catalog| {
        catalog
            .digest()
            .map_err(AcceptanceQualificationError::Catalog)
    })
    .unwrap_or_else(|_| EvidenceDigest::from_bytes(b"invalid acceptance test catalog"));
    let run = RunIdentity::new(
        invocation,
        subject.digest(),
        "acacia-acceptance test",
        report.target().environment().as_str(),
        test_run_provenance(digest),
    )
    .unwrap();
    AutomatedEvidenceEnvelope::new(report, run, subject).unwrap()
}

pub(super) fn report(scenarios: Vec<ScenarioEvidence>) -> EvidenceReport {
    let first = scenarios
        .first()
        .expect("test evidence report must not be empty");
    let target = first.platform_target.map_or_else(
        || ExecutionTarget::new(first.automation, first.environment),
        |platform_target| ExecutionTarget::for_platform(first.automation, platform_target),
    );
    EvidenceReport::new(target, scenarios).unwrap()
}

pub(super) fn qualify(
    repository: &TempRepository,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    report: EvidenceReport,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
    let reviewed = reviewed_corpus(repository);
    let envelope = envelope_for_reviewed(
        &reviewed,
        metadata,
        fixtures,
        report,
        "acceptance-qualification-test",
    );
    super::qualify_acceptance_report(
        &reviewed,
        fixtures,
        &envelope,
        TEST_REVISION,
        "evidence.tsv",
    )
}
