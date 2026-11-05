use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use acacia_validation::{
    EvidenceDigest, GitCommit, NamedDigest, RepositoryState, RunIdentity, RunProvenance,
    RunProvenanceInput, ToolVersion,
};

use super::{AcceptanceQualification, AcceptanceQualificationError, INVENTORY_DOCUMENT};
use crate::{
    AcceptanceEnvironment, AutomatedEvidenceEnvelope, AutomatedEvidenceReport,
    AutomatedRunAuthority, AutomatedRunSubject, AutomationMode, CapabilityExecutionDecision,
    ClockControl, ExecutionTarget, FeatureCorpusSnapshot, FixtureFileIdentity, FixtureIdentity,
    FixtureSourceKind, InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ObservationId, ObservationUnit, ObservationValue, ObservedObservation, RandomnessControl,
    ReviewedFeatureCorpus, ScenarioArtifactSet, ScenarioCatalog, ScenarioMetadata,
    ScenarioReviewStatus, ScenarioTeardownReport,
    contract::TestAuthorityScenario,
    evidence::{
        AutomatedScenarioEvidenceRecord, ScenarioOutcomeEvidence,
        outcome::CompletedScenarioEvidence,
    },
    fixture::fixture_content_digest,
    scenario::ScenarioCompletionDraft,
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) const TEST_REVISION: &str = "1111111111111111111111111111111111111111";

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

pub(super) struct TestAutomatedEvidence {
    pub(super) envelope: AutomatedEvidenceEnvelope,
    pub(super) authority: AutomatedRunAuthority,
}

pub(super) fn automated_report(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    target: ExecutionTarget,
) -> AutomatedEvidenceReport {
    automated_report_with_catalog_digest(
        reviewed,
        fixtures,
        target,
        reviewed.catalog_digest().clone(),
    )
}

pub(super) fn automated_report_with_catalog_digest(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    target: ExecutionTarget,
    catalog_digest: EvidenceDigest,
) -> AutomatedEvidenceReport {
    let selected = reviewed
        .metadata()
        .iter()
        .filter(|metadata| target.matches(metadata))
        .collect::<Vec<_>>();
    let expected = selected
        .iter()
        .flat_map(|metadata| metadata.execution_ids())
        .collect::<BTreeSet<_>>();
    let mut records = Vec::new();
    for metadata in selected {
        for execution_id in metadata.execution_ids() {
            let authority = reviewed.evidence_authority(&execution_id).unwrap();
            let outcome = if authority.review_status() == ScenarioReviewStatus::Disputed {
                ScenarioOutcomeEvidence::disputed(&authority).unwrap()
            } else {
                completed_outcome(&authority)
            };
            records.push(
                AutomatedScenarioEvidenceRecord::from_runtime(
                    &authority,
                    Some(fixtures[metadata.scenario_id.as_str()].clone()),
                    outcome,
                )
                .unwrap(),
            );
        }
    }
    AutomatedEvidenceReport::new(target, catalog_digest, expected, records, Vec::new()).unwrap()
}

fn completed_outcome(
    authority: &crate::contract::ScenarioEvidenceAuthority,
) -> ScenarioOutcomeEvidence {
    completed_outcome_with_result(authority, true)
}

pub(super) fn completed_outcome_with_result(
    authority: &crate::contract::ScenarioEvidenceAuthority,
    result: bool,
) -> ScenarioOutcomeEvidence {
    let metadata = authority.metadata();
    let execution_id = authority.execution_id().clone();
    let installed_clock = match metadata.clock {
        ClockControl::None => InstalledClockControl::None,
        ClockControl::Fixed(timestep) => InstalledClockControl::FixedSeconds {
            seconds_bits: crate::scenario::fixed_timestep_seconds(timestep)
                .unwrap()
                .to_bits(),
        },
        ClockControl::Wall => InstalledClockControl::Wall,
    };
    let installed_randomness = match metadata.randomness {
        RandomnessControl::None => InstalledRandomnessControl::None,
        RandomnessControl::Seed(seed) => InstalledRandomnessControl::Seed(seed),
    };
    let workspace = PathBuf::from("/qualification-test-workspace");
    let completion = ScenarioCompletionDraft {
        workspace_root: Some(workspace.clone()),
        installed_adapters: metadata
            .adapters
            .iter()
            .copied()
            .map(|adapter| {
                InstalledAdapterReport::observed_for_test(
                    adapter,
                    workspace.clone(),
                    InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
                    installed_clock,
                    installed_randomness,
                )
            })
            .collect(),
        capability_decision: CapabilityExecutionDecision::for_test(execution_id, Vec::new()),
        observations: vec![ObservedObservation::new(
            ObservationId::parse("scenario.result").unwrap(),
            ObservationUnit::Unitless,
            ObservationValue::Bool(result),
        )],
        artifacts: ScenarioArtifactSet::default(),
        negative_controls: Vec::new(),
        failures: Vec::new(),
        skips: Vec::new(),
        duration: Duration::from_millis(1),
    };
    ScenarioOutcomeEvidence::completed(
        authority,
        CompletedScenarioEvidence::from_completion(
            completion,
            Vec::new(),
            Vec::new(),
            ScenarioTeardownReport::successful_for_test(),
        ),
    )
    .unwrap()
}

pub(super) fn envelope(
    repository: &TempRepository,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    target: ExecutionTarget,
    invocation: &str,
) -> TestAutomatedEvidence {
    let reviewed = reviewed_corpus(repository);
    let report = automated_report(&reviewed, fixtures, target);
    envelope_for_reviewed(&reviewed, fixtures, report, invocation)
}

pub(super) fn envelope_for_reviewed(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    report: AutomatedEvidenceReport,
    invocation: &str,
) -> TestAutomatedEvidence {
    let fixture_digest = crate::fixture_inventory_digest(fixtures)
        .unwrap_or_else(|_| EvidenceDigest::from_bytes(b"invalid empty fixture inventory"));
    let subject = AutomatedRunSubject::new(
        report.target(),
        EvidenceDigest::from_bytes(b"acceptance test executable"),
        reviewed.digest().clone(),
        fixture_digest.clone(),
        TEST_REVISION,
    );
    let payload = AutomatedEvidenceEnvelope::canonical_payload_digest(&report, &subject).unwrap();
    let formal_catalog =
        super::acceptance_catalog_digest(reviewed, TEST_REVISION, report.target()).unwrap();
    let run = RunIdentity::new(
        invocation,
        payload.clone(),
        "acacia-acceptance test",
        report.target().environment().as_str(),
        exact_run_provenance(formal_catalog, fixture_digest, payload),
    )
    .unwrap();
    let authority = AutomatedRunAuthority::new(subject.clone(), run.clone());
    let envelope = AutomatedEvidenceEnvelope::new(report, run, subject).unwrap();
    TestAutomatedEvidence {
        envelope,
        authority,
    }
}

pub(super) fn exact_run_provenance(
    catalog_digest: EvidenceDigest,
    fixture_digest: EvidenceDigest,
    payload_digest: EvidenceDigest,
) -> RunProvenance {
    RunProvenance::new(RunProvenanceInput {
        repository: RepositoryState::new(GitCommit::parse(TEST_REVISION).unwrap(), false),
        catalog_digest,
        host_triple: "test-host".to_owned(),
        tool_versions: vec![ToolVersion::new("acacia-acceptance", "test").unwrap()],
        features: Vec::new(),
        seed: None,
        fixture_digests: vec![NamedDigest::new("fixture-inventory", fixture_digest).unwrap()],
        log_digests: vec![NamedDigest::new("acceptance-report", payload_digest).unwrap()],
    })
    .unwrap()
}

pub(super) fn qualify(
    repository: &TempRepository,
    metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
    let reviewed = reviewed_corpus(repository);
    let target = ExecutionTarget::from_metadata(
        metadata
            .first()
            .expect("qualification test metadata must not be empty"),
    );
    let captured_fixtures = self::fixtures(metadata);
    let evidence = envelope(
        repository,
        &captured_fixtures,
        target,
        "acceptance-qualification-test",
    );
    super::qualify_acceptance_report(
        &reviewed,
        fixtures,
        &evidence.envelope,
        &evidence.authority,
        TEST_REVISION,
        "evidence.ndjson",
    )
}
