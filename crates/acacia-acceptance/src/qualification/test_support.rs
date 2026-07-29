use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, OracleClass, OracleIndependence, RequirementCriticality,
    RequirementId, RunIdentity, ValidationOutcome,
};

use super::{
    catalog_from_metadata, AcceptanceQualification, AcceptanceQualificationError,
    TrustedRepository, INVENTORY_DOCUMENT,
};
use crate::{
    contract::{criticality_tag, ScenarioApprovalSpec},
    evidence::test_run_provenance,
    fixture::fixture_content_digest,
    AcceptanceEnvironment, AutomatedEvidenceEnvelope, AutomatedRunSubject, EvidenceReport,
    ExecutionClass, FeatureCorpusSnapshot, FixedTimestep, FixtureFileIdentity, FixtureIdentity,
    FixtureSourceKind, GherkinScenarioId, RandomnessControl, ReviewedFeatureCorpus,
    ScenarioCatalog, ScenarioDeterminism, ScenarioEvidence, ScenarioMetadata,
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) struct TempRepository {
    root: PathBuf,
    approvals: RefCell<Vec<ScenarioApprovalSpec>>,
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
            approvals: RefCell::new(Vec::new()),
        }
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
        let (oracle_tag, independence_tag, oracle_class, oracle_independence) =
            if execution_class == ExecutionClass::Manual {
                (
                    "human-review",
                    "independent-human-judgment",
                    OracleClass::HumanReview,
                    OracleIndependence::IndependentHumanJudgment,
                )
            } else {
                (
                    "metamorphic",
                    "independently-derived",
                    OracleClass::Metamorphic,
                    OracleIndependence::IndependentlyDerived,
                )
            };
        let (environment_tag, environment) = if execution_class == ExecutionClass::Gpu {
            ("gpu", AcceptanceEnvironment::Gpu)
        } else {
            ("headless", AcceptanceEnvironment::Headless)
        };
        let determinism = scenario_determinism(execution_class);
        let determinism_tags = if execution_class == ExecutionClass::Deterministic {
            " @randomness:none @timestep:1/60"
        } else {
            ""
        };
        let source = format!(
            "Feature: Qualification fixture\n\n  @scenario:{id} \
             @requirement:runtime.qualification.{id} \
             @criticality:{} @oracle:{oracle_tag} \
             @independence:{independence_tag} @environment:{environment_tag} \
             @{}{determinism_tags}\n  \
             Scenario: {scenario_name}\n    Given prepared\n    When exercised\n    Then observed\n",
            criticality_tag(criticality),
            execution_class.tag()
        );
        let relative = Path::new(INVENTORY_DOCUMENT).join(format!("{id}.feature"));
        let scenario_id = GherkinScenarioId::parse(id).unwrap();
        self.approvals.borrow_mut().push(ScenarioApprovalSpec {
            scenario_id: scenario_id.clone(),
            requirement_id: RequirementId::parse(format!("runtime.qualification.{id}")).unwrap(),
            evidence_id: EvidenceDefinitionId::parse(format!("acceptance.{id}")).unwrap(),
            criticality,
            oracle_class,
            oracle_independence,
            environment,
            execution_class,
            determinism,
            reviewed_source_path: relative.clone(),
            reviewed_source_digest: EvidenceDigest::from_bytes(source.as_bytes()),
        });
        fs::write(self.root.join(&relative), source).unwrap();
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
    let id = test_scenario_id(id);
    let id = id.as_str();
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
        scenario_id: GherkinScenarioId::parse(id).unwrap(),
        requirement_id: RequirementId::parse(format!("runtime.qualification.{id}")).unwrap(),
        criticality,
        oracle_class,
        oracle_independence,
        environment,
        execution_class,
        determinism: scenario_determinism(execution_class),
    }
}

pub(super) fn scenario_evidence(metadata: &ScenarioMetadata) -> ScenarioEvidence {
    ScenarioEvidence {
        scenario_id: metadata.scenario_id.to_string(),
        requirement_id: metadata.requirement_id.clone(),
        criticality: metadata.criticality,
        oracle_class: metadata.oracle_class,
        oracle_independence: metadata.oracle_independence,
        environment: metadata.environment,
        execution_class: metadata.execution_class,
        determinism: metadata.determinism,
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
    ScenarioCatalog::approved_for_tests(repository.approvals.borrow().clone())
}

pub(super) fn feature_snapshot(repository: &TempRepository) -> FeatureCorpusSnapshot {
    FeatureCorpusSnapshot::capture(repository.root().join(INVENTORY_DOCUMENT))
        .expect("qualification test feature snapshot is readable")
}

pub(super) fn reviewed_corpus(repository: &TempRepository) -> ReviewedFeatureCorpus {
    approved_catalog(repository)
        .review_for_tests(repository.root(), feature_snapshot(repository))
        .expect("explicit qualification test approvals match the immutable feature snapshot")
}

fn test_scenario_id(id: &str) -> GherkinScenarioId {
    GherkinScenarioId::parse(id)
        .or_else(|_| GherkinScenarioId::parse(format!("qualification-{id}")))
        .expect("qualification test IDs can be made canonical")
}

fn scenario_determinism(execution_class: ExecutionClass) -> ScenarioDeterminism {
    if execution_class == ExecutionClass::Deterministic {
        ScenarioDeterminism {
            randomness: Some(RandomnessControl::None),
            fixed_timestep: Some(FixedTimestep::parse("1/60").unwrap()),
        }
    } else {
        ScenarioDeterminism::default()
    }
}

pub(super) fn run_provenance(
    repository: &TempRepository,
    metadata: &[ScenarioMetadata],
    execution_class: ExecutionClass,
) -> acacia_validation::RunProvenance {
    let reviewed = reviewed_corpus(repository);
    let catalog_digest = (|| {
        let repository = TrustedRepository::open(&reviewed)?;
        let selected = metadata
            .iter()
            .filter(|scenario| scenario.execution_class == execution_class)
            .cloned()
            .collect::<Vec<_>>();
        catalog_from_metadata(
            &repository,
            reviewed.catalog(),
            &selected,
            TEST_REVISION,
            Some(execution_class),
        )?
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
        report.execution_class(),
        EvidenceDigest::from_bytes(b"acceptance test executable"),
        reviewed.digest().clone(),
        fixture_digest,
        TEST_REVISION,
    );
    let environment = report
        .scenarios()
        .first()
        .expect("qualification test reports contain evidence")
        .environment
        .as_str();
    let repository = TrustedRepository::open(reviewed).unwrap();
    let selected = metadata
        .iter()
        .filter(|scenario| scenario.execution_class == report.execution_class())
        .cloned()
        .collect::<Vec<_>>();
    let digest = catalog_from_metadata(
        &repository,
        reviewed.catalog(),
        &selected,
        TEST_REVISION,
        Some(report.execution_class()),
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
        environment,
        test_run_provenance(digest),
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
