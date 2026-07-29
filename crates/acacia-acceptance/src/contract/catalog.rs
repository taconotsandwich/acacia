use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
    sync::OnceLock,
};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioBinding, GherkinScenarioId, OracleClass,
    OracleIndependence, RequirementCriticality, RequirementId,
};

use super::{
    validate_feature_schema, AcceptanceEnvironment, ExecutionClass, FixedTimestep,
    RandomnessControl, ScenarioDeterminism, ScenarioMetadata,
};
use crate::feature_identity::FeatureCorpusSnapshot;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ScenarioReviewStatus {
    Approved,
    Disputed,
}

impl ScenarioReviewStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::Disputed => "disputed",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioCatalogEntry {
    binding: GherkinScenarioBinding,
    criticality: RequirementCriticality,
    oracle_class: OracleClass,
    oracle_independence: OracleIndependence,
    environment: AcceptanceEnvironment,
    execution_class: ExecutionClass,
    determinism: ScenarioDeterminism,
    review_status: ScenarioReviewStatus,
    reviewed_source_path: Option<PathBuf>,
    reviewed_source_digest: Option<EvidenceDigest>,
}

impl ScenarioCatalogEntry {
    #[must_use]
    pub fn scenario_id(&self) -> &GherkinScenarioId {
        self.binding.scenario_id()
    }

    #[must_use]
    pub fn requirement_id(&self) -> &RequirementId {
        self.binding.requirement_id()
    }

    #[must_use]
    pub fn evidence_id(&self) -> &EvidenceDefinitionId {
        self.binding.evidence_id()
    }

    #[must_use]
    pub const fn review_status(&self) -> ScenarioReviewStatus {
        self.review_status
    }

    #[must_use]
    pub fn reviewed_source_digest(&self) -> Option<&EvidenceDigest> {
        self.reviewed_source_digest.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioCatalog {
    entries: Vec<ScenarioCatalogEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewedFeatureCorpus {
    repository_root: PathBuf,
    snapshot: FeatureCorpusSnapshot,
    metadata: Vec<ScenarioMetadata>,
    catalog: ScenarioCatalog,
}

impl ReviewedFeatureCorpus {
    #[must_use]
    pub fn features(&self) -> &[cucumber::gherkin::Feature] {
        self.snapshot.features()
    }

    #[must_use]
    pub fn metadata(&self) -> &[ScenarioMetadata] {
        &self.metadata
    }

    #[must_use]
    pub fn digest(&self) -> &EvidenceDigest {
        self.snapshot.digest()
    }

    pub(crate) fn repository_root(&self) -> &Path {
        &self.repository_root
    }

    pub(crate) fn snapshot(&self) -> &FeatureCorpusSnapshot {
        &self.snapshot
    }

    pub(crate) fn catalog(&self) -> &ScenarioCatalog {
        &self.catalog
    }
}

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct ScenarioApprovalSpec {
    pub(crate) scenario_id: GherkinScenarioId,
    pub(crate) requirement_id: RequirementId,
    pub(crate) evidence_id: EvidenceDefinitionId,
    pub(crate) criticality: RequirementCriticality,
    pub(crate) oracle_class: OracleClass,
    pub(crate) oracle_independence: OracleIndependence,
    pub(crate) environment: AcceptanceEnvironment,
    pub(crate) execution_class: ExecutionClass,
    pub(crate) determinism: ScenarioDeterminism,
    pub(crate) reviewed_source_path: PathBuf,
    pub(crate) reviewed_source_digest: EvidenceDigest,
}

impl ScenarioCatalog {
    fn new(entries: Vec<ScenarioCatalogEntry>) -> Result<Self, String> {
        if entries.is_empty() {
            return Err("scenario catalog must not be empty".to_owned());
        }
        let mut scenario_ids = BTreeSet::new();
        let mut evidence_ids = BTreeSet::new();
        for entry in &entries {
            if !scenario_ids.insert(entry.scenario_id()) {
                return Err(format!(
                    "scenario catalog contains duplicate scenario ID `{}`",
                    entry.scenario_id()
                ));
            }
            if !evidence_ids.insert(entry.evidence_id()) {
                return Err(format!(
                    "scenario catalog contains duplicate evidence ID `{}`",
                    entry.evidence_id()
                ));
            }
        }
        Ok(Self { entries })
    }

    #[must_use]
    pub fn entries(&self) -> &[ScenarioCatalogEntry] {
        &self.entries
    }

    pub(crate) fn validate_subset(&self, metadata: &[ScenarioMetadata]) -> Vec<String> {
        let known_requirements = self
            .entries
            .iter()
            .map(ScenarioCatalogEntry::requirement_id)
            .collect::<BTreeSet<_>>();
        let by_scenario = self
            .entries
            .iter()
            .map(|entry| (entry.scenario_id(), entry))
            .collect::<BTreeMap<_, _>>();
        let mut violations = Vec::new();
        for scenario in metadata {
            let location = metadata_location(scenario);
            if !known_requirements.contains(&scenario.requirement_id) {
                violations.push(format!(
                    "{location}: unknown requirement ID `{}`; it is absent from the closed \
                     acceptance scenario catalog",
                    scenario.requirement_id
                ));
                continue;
            }
            let Some(entry) = by_scenario.get(&scenario.scenario_id) else {
                violations.push(format!(
                    "{location}: unknown scenario ID `{}`; it is absent from the closed \
                     acceptance scenario catalog",
                    scenario.scenario_id
                ));
                continue;
            };
            if entry.requirement_id() != &scenario.requirement_id {
                violations.push(format!(
                    "{location}: scenario `{}` is catalog-bound to requirement `{}`, not `{}`",
                    scenario.scenario_id,
                    entry.requirement_id(),
                    scenario.requirement_id
                ));
            }
            if entry.criticality != scenario.criticality
                || entry.oracle_class != scenario.oracle_class
                || entry.oracle_independence != scenario.oracle_independence
                || entry.environment != scenario.environment
                || entry.execution_class != scenario.execution_class
                || entry.determinism != scenario.determinism
            {
                violations.push(format!(
                    "{location}: authored qualification metadata for scenario `{}` differs from \
                     its closed catalog entry",
                    scenario.scenario_id
                ));
            }
        }
        violations
    }

    pub(crate) fn validate_complete(&self, metadata: &[ScenarioMetadata]) -> Vec<String> {
        let mut violations = self.validate_subset(metadata);
        let expected = self
            .entries
            .iter()
            .map(ScenarioCatalogEntry::scenario_id)
            .collect::<BTreeSet<_>>();
        let actual = metadata
            .iter()
            .map(|scenario| &scenario.scenario_id)
            .collect::<BTreeSet<_>>();
        if expected != actual {
            let missing = expected
                .difference(&actual)
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            let unexpected = actual
                .difference(&expected)
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            violations.push(format!(
                "feature inventory does not exactly match the closed scenario catalog; \
                 missing={missing:?}, unexpected={unexpected:?}"
            ));
        }
        violations
    }

    pub(crate) fn review(
        &self,
        repository_root: &Path,
        snapshot: FeatureCorpusSnapshot,
    ) -> Result<ReviewedFeatureCorpus, String> {
        let repository_root = fs::canonicalize(repository_root).map_err(|error| {
            format!(
                "resolve authoritative repository root {}: {error}",
                repository_root.display()
            )
        })?;
        let trusted_inventory = repository_root.join("crates/acacia-acceptance/tests/features");
        if let Some(source) = snapshot
            .sources()
            .iter()
            .find(|source| !source.source_path.starts_with(&trusted_inventory))
        {
            return Err(format!(
                "immutable feature source {} is outside trusted feature inventory {}",
                source.source_path.display(),
                trusted_inventory.display()
            ));
        }
        let metadata =
            validate_feature_schema(snapshot.features()).map_err(|error| error.to_string())?;
        let violations = self.validate_complete(&metadata);
        if !violations.is_empty() {
            return Err(format!(
                "feature inventory is not an exact closed-catalog match: {}",
                violations.join("; ")
            ));
        }
        let mut disputed = Vec::new();
        let mut reviewed_sources = BTreeSet::new();
        for scenario in &metadata {
            let Some(entry) = self
                .entries
                .iter()
                .find(|entry| entry.scenario_id() == &scenario.scenario_id)
            else {
                return Err(format!(
                    "scenario `{}` is absent from the closed acceptance scenario catalog",
                    scenario.scenario_id
                ));
            };
            if entry.requirement_id() != &scenario.requirement_id {
                return Err(format!(
                    "scenario `{}` is not bound to requirement `{}` by the closed acceptance \
                     scenario catalog",
                    scenario.scenario_id, scenario.requirement_id
                ));
            }
            if entry.review_status == ScenarioReviewStatus::Disputed {
                disputed.push(scenario.scenario_id.to_string());
                continue;
            }
            let reviewed_digest = entry.reviewed_source_digest.as_ref().ok_or_else(|| {
                format!(
                    "approved scenario `{}` has no reviewed source digest",
                    scenario.scenario_id
                )
            })?;
            let reviewed_path = entry.reviewed_source_path.as_ref().ok_or_else(|| {
                format!(
                    "approved scenario `{}` has no reviewed source path",
                    scenario.scenario_id
                )
            })?;
            if reviewed_path.as_os_str().is_empty()
                || !reviewed_path
                    .components()
                    .all(|component| matches!(component, Component::Normal(_)))
            {
                return Err(format!(
                    "approved scenario `{}` has a non-canonical reviewed source path {}",
                    scenario.scenario_id,
                    reviewed_path.display()
                ));
            }
            let expected_source = repository_root.join(reviewed_path);
            if !expected_source.starts_with(&trusted_inventory) {
                return Err(format!(
                    "approved scenario `{}` has reviewed source path {} outside trusted feature \
                     inventory {}",
                    scenario.scenario_id,
                    reviewed_path.display(),
                    trusted_inventory.display()
                ));
            }
            let source = snapshot.source(&scenario.source_path).ok_or_else(|| {
                format!(
                    "reviewed source for scenario `{}` at {} is absent from the immutable feature snapshot",
                    scenario.scenario_id,
                    scenario.source_path.display()
                )
            })?;
            if source.source_path != expected_source {
                return Err(format!(
                    "reviewed source path for scenario `{}` is {}, not approved path {}",
                    scenario.scenario_id,
                    source.source_path.display(),
                    expected_source.display()
                ));
            }
            if &source.content_digest != reviewed_digest {
                return Err(format!(
                    "reviewed source digest for scenario `{}` does not match {}",
                    scenario.scenario_id,
                    source.source_path.display()
                ));
            }
            reviewed_sources.insert(source.source_path.clone());
        }
        if !disputed.is_empty() {
            return Err(format!(
                "acceptance scenarios remain disputed and cannot qualify evidence before review: \
                 {disputed:?}"
            ));
        }
        let unreviewed_sources = snapshot
            .sources()
            .iter()
            .filter(|source| !reviewed_sources.contains(&source.source_path))
            .map(|source| source.source_path.display().to_string())
            .collect::<Vec<_>>();
        if !unreviewed_sources.is_empty() {
            return Err(format!(
                "immutable feature snapshot contains sources with no approved catalog scenario: \
                 {unreviewed_sources:?}"
            ));
        }
        Ok(ReviewedFeatureCorpus {
            repository_root,
            snapshot,
            metadata,
            catalog: self.clone(),
        })
    }

    pub(crate) fn evidence_id(
        &self,
        scenario_id: &GherkinScenarioId,
    ) -> Option<&EvidenceDefinitionId> {
        self.entries
            .iter()
            .find(|entry| entry.scenario_id() == scenario_id)
            .map(ScenarioCatalogEntry::evidence_id)
    }

    #[cfg(test)]
    pub(crate) fn approved_for_tests(approvals: Vec<ScenarioApprovalSpec>) -> Self {
        let entries = approvals
            .iter()
            .map(|approval| ScenarioCatalogEntry {
                binding: GherkinScenarioBinding::new(
                    approval.scenario_id.clone(),
                    approval.requirement_id.clone(),
                    approval.evidence_id.clone(),
                ),
                criticality: approval.criticality,
                oracle_class: approval.oracle_class,
                oracle_independence: approval.oracle_independence,
                environment: approval.environment,
                execution_class: approval.execution_class,
                determinism: approval.determinism,
                review_status: ScenarioReviewStatus::Approved,
                reviewed_source_path: Some(approval.reviewed_source_path.clone()),
                reviewed_source_digest: Some(approval.reviewed_source_digest.clone()),
            })
            .collect();
        Self::new(entries).expect("explicit test approvals produce a valid scenario catalog")
    }

    #[cfg(test)]
    pub(crate) fn review_for_tests(
        &self,
        repository_root: &Path,
        snapshot: FeatureCorpusSnapshot,
    ) -> Result<ReviewedFeatureCorpus, String> {
        self.review(repository_root, snapshot)
    }
}

#[must_use]
pub fn checked_in_scenario_catalog() -> &'static ScenarioCatalog {
    static CATALOG: OnceLock<ScenarioCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        ScenarioCatalog::new(
            [
                (
                    "runtime-play-smoke-001",
                    "runtime.play-mode.snapshot",
                    "acceptance.runtime-play-smoke-001",
                    OracleClass::StateTransition,
                ),
                (
                    "runtime-physics-gravity-001",
                    "runtime.physics.deterministic-gravity",
                    "acceptance.runtime-physics-gravity-001",
                    OracleClass::Property,
                ),
                (
                    "runtime-play-reset-001",
                    "runtime.play-mode.authored-state-reset",
                    "acceptance.runtime-play-reset-001",
                    OracleClass::StateTransition,
                ),
                (
                    "runtime-physics-frame-partition-001",
                    "runtime.physics.frame-partition-determinism",
                    "acceptance.runtime-physics-frame-partition-001",
                    OracleClass::Metamorphic,
                ),
            ]
            .into_iter()
            .map(
                |(scenario, requirement, evidence, oracle_class)| ScenarioCatalogEntry {
                    binding: GherkinScenarioBinding::new(
                        GherkinScenarioId::parse(scenario)
                            .expect("checked-in scenario catalog IDs are valid"),
                        RequirementId::parse(requirement)
                            .expect("checked-in scenario requirement IDs are valid"),
                        EvidenceDefinitionId::parse(evidence)
                            .expect("checked-in scenario evidence IDs are valid"),
                    ),
                    criticality: RequirementCriticality::Required,
                    oracle_class,
                    oracle_independence: OracleIndependence::IndependentlyDerived,
                    environment: AcceptanceEnvironment::Headless,
                    execution_class: ExecutionClass::Deterministic,
                    determinism: ScenarioDeterminism {
                        randomness: Some(RandomnessControl::None),
                        fixed_timestep: Some(
                            FixedTimestep::parse("1/60")
                                .expect("checked-in fixed timestep is canonical"),
                        ),
                    },
                    review_status: ScenarioReviewStatus::Disputed,
                    reviewed_source_path: None,
                    reviewed_source_digest: None,
                },
            )
            .collect(),
        )
        .expect("checked-in acceptance scenario catalog is valid")
    })
}

fn metadata_location(metadata: &ScenarioMetadata) -> String {
    let path = metadata
        .source_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("<unknown>");
    format!("{path}:{}", metadata.source_line)
}
