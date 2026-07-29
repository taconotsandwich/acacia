use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        OnceLock,
    },
};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioBinding, GherkinScenarioId, OracleClass,
    OracleIndependence, RequirementCriticality, RequirementId,
};

use super::{
    validate_feature_schema, AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep,
    PlatformTarget, RandomnessControl, ScenarioAdapter, ScenarioCapability, ScenarioMetadata,
};
use crate::feature_identity::FeatureCorpusSnapshot;

#[cfg(test)]
mod test_authority;
#[cfg(test)]
pub(crate) use test_authority::TestAuthorityScenario;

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
    automation: AutomationMode,
    clock: ClockControl,
    randomness: RandomnessControl,
    environment: AcceptanceEnvironment,
    platform_target: Option<PlatformTarget>,
    adapters: BTreeSet<ScenarioAdapter>,
    capabilities: BTreeSet<ScenarioCapability>,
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

#[derive(Debug)]
pub struct ReviewedFeatureExecution {
    root: PathBuf,
}

impl ReviewedFeatureExecution {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for ReviewedFeatureExecution {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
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

    pub fn materialize_for_execution(&self) -> Result<ReviewedFeatureExecution, String> {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let inventory = self
            .repository_root
            .join("crates/acacia-acceptance/tests/features");
        let root = std::env::temp_dir().join(format!(
            "acacia-reviewed-features-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).map_err(|error| {
            format!(
                "create immutable reviewed execution directory {}: {error}",
                root.display()
            )
        })?;
        let execution = ReviewedFeatureExecution { root };
        for source in self.snapshot.sources() {
            let relative = source.source_path.strip_prefix(&inventory).map_err(|_| {
                format!(
                    "reviewed source {} is outside trusted inventory {}",
                    source.source_path.display(),
                    inventory.display()
                )
            })?;
            let destination = execution.root.join(relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    format!(
                        "create reviewed execution directory {}: {error}",
                        parent.display()
                    )
                })?;
            }
            fs::write(&destination, &source.contents).map_err(|error| {
                format!(
                    "write reviewed execution source {}: {error}",
                    destination.display()
                )
            })?;
        }
        Ok(execution)
    }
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
                || entry.automation != scenario.automation
                || entry.clock != scenario.clock
                || entry.randomness != scenario.randomness
                || entry.environment != scenario.environment
                || entry.platform_target != scenario.platform_target
                || entry.adapters != scenario.adapters
                || entry.capabilities != scenario.capabilities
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
            let source = snapshot.source(&scenario.source_path).ok_or_else(|| {
                format!(
                    "source for scenario `{}` at {} is absent from the immutable feature snapshot",
                    scenario.scenario_id,
                    scenario.source_path.display()
                )
            })?;
            reviewed_sources.insert(source.source_path.clone());
            let approval = match (
                entry.review_status,
                entry.reviewed_source_path.as_ref(),
                entry.reviewed_source_digest.as_ref(),
            ) {
                (ScenarioReviewStatus::Approved, Some(path), Some(digest)) => Some((path, digest)),
                (ScenarioReviewStatus::Approved, None, _) => {
                    return Err(format!(
                        "approved scenario `{}` has no reviewed source path",
                        scenario.scenario_id
                    ));
                }
                (ScenarioReviewStatus::Approved, _, None) => {
                    return Err(format!(
                        "approved scenario `{}` has no reviewed source digest",
                        scenario.scenario_id
                    ));
                }
                (ScenarioReviewStatus::Disputed, Some(path), Some(digest)) => Some((path, digest)),
                (ScenarioReviewStatus::Disputed, None, None) => None,
                (ScenarioReviewStatus::Disputed, _, _) => {
                    return Err(format!(
                        "disputed scenario `{}` must declare both reviewed source path and digest \
                         or neither",
                        scenario.scenario_id
                    ));
                }
            };
            let Some((reviewed_path, reviewed_digest)) = approval else {
                continue;
            };
            if reviewed_path.as_os_str().is_empty()
                || !reviewed_path
                    .components()
                    .all(|component| matches!(component, Component::Normal(_)))
            {
                return Err(format!(
                    "reviewed scenario `{}` has a non-canonical source path {}",
                    scenario.scenario_id,
                    reviewed_path.display()
                ));
            }
            let expected_source = repository_root.join(reviewed_path);
            if !expected_source.starts_with(&trusted_inventory) {
                return Err(format!(
                    "reviewed scenario `{}` has source path {} outside trusted feature \
                     inventory {}",
                    scenario.scenario_id,
                    reviewed_path.display(),
                    trusted_inventory.display()
                ));
            }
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
        }
        let unreviewed_sources = snapshot
            .sources()
            .iter()
            .filter(|source| !reviewed_sources.contains(&source.source_path))
            .map(|source| source.source_path.display().to_string())
            .collect::<Vec<_>>();
        if !unreviewed_sources.is_empty() {
            return Err(format!(
                "immutable feature snapshot contains sources with no reviewed catalog scenario: \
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
                    automation: AutomationMode::Automated,
                    clock: ClockControl::Fixed(
                        FixedTimestep::parse("1/60")
                            .expect("checked-in fixed timestep is canonical"),
                    ),
                    randomness: RandomnessControl::None,
                    environment: AcceptanceEnvironment::Headless,
                    platform_target: None,
                    adapters: BTreeSet::from([ScenarioAdapter::RuntimePlay]),
                    capabilities: BTreeSet::new(),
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
