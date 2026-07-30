use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioBinding, GherkinScenarioId, OracleClass,
    OracleIndependence, RequirementCriticality, RequirementId,
};

use super::{
    validate_feature_schema, AcceptanceEnvironment, AutomationMode, ClockControl, PlatformTarget,
    RandomnessControl, ScenarioAdapter, ScenarioCapability, ScenarioExecutionId, ScenarioMetadata,
};
use crate::{feature_identity::FeatureCorpusSnapshot, FixtureSourceKind};

mod authority_validation;
#[cfg(test)]
mod authority_validation_tests;
mod checked_in;
mod evidence_authority;
mod policy;
#[cfg(test)]
mod policy_digest_tests;
#[cfg(test)]
mod policy_tests;
mod reviewed_digest;
mod reviewed_execution;
#[cfg(test)]
mod test_authority;
pub use checked_in::checked_in_scenario_catalog;
pub(crate) use evidence_authority::ScenarioEvidenceAuthority;
pub(crate) use policy::ScenarioEvidencePolicy;
pub(crate) use policy::ScenarioNegativeControlBinding;
use reviewed_digest::reviewed_catalog_digest;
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

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FixtureLayout {
    Project,
    Directory,
}

impl FixtureLayout {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Directory => "directory",
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ScenarioInputAuthority {
    Constructed,
    Fixture {
        source_kind: FixtureSourceKind,
        name: String,
        layout: FixtureLayout,
    },
}

impl ScenarioInputAuthority {
    #[must_use]
    pub const fn constructed() -> Self {
        Self::Constructed
    }

    #[must_use]
    pub fn project(source_kind: FixtureSourceKind, name: impl Into<String>) -> Self {
        Self::Fixture {
            source_kind,
            name: name.into(),
            layout: FixtureLayout::Project,
        }
    }

    #[must_use]
    pub fn directory(source_kind: FixtureSourceKind, name: impl Into<String>) -> Self {
        Self::Fixture {
            source_kind,
            name: name.into(),
            layout: FixtureLayout::Directory,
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
    input_authority: ScenarioInputAuthority,
    evidence_policy: ScenarioEvidencePolicy,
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
    pub const fn input_authority(&self) -> &ScenarioInputAuthority {
        &self.input_authority
    }

    #[must_use]
    pub const fn review_status(&self) -> ScenarioReviewStatus {
        self.review_status
    }

    #[must_use]
    pub fn reviewed_source_digest(&self) -> Option<&EvidenceDigest> {
        self.reviewed_source_digest.as_ref()
    }

    #[must_use]
    pub(crate) const fn audit_evidence_policy(&self) -> &ScenarioEvidencePolicy {
        &self.evidence_policy
    }

    fn evidence_authority(
        &self,
        execution_id: ScenarioExecutionId,
        metadata: &ScenarioMetadata,
        reviewed_source_path: &Path,
        reviewed_source_digest: &EvidenceDigest,
        corpus_digest: &EvidenceDigest,
    ) -> Result<ScenarioEvidenceAuthority, String> {
        ScenarioEvidenceAuthority::from_catalog_entry(
            self,
            execution_id,
            metadata,
            reviewed_source_path,
            reviewed_source_digest,
            corpus_digest,
        )
    }

    fn matches_metadata(&self, metadata: &ScenarioMetadata) -> bool {
        self.scenario_id() == &metadata.scenario_id
            && self.requirement_id() == &metadata.requirement_id
            && self.criticality == metadata.criticality
            && self.oracle_class == metadata.oracle_class
            && self.oracle_independence == metadata.oracle_independence
            && self.automation == metadata.automation
            && self.clock == metadata.clock
            && self.randomness == metadata.randomness
            && self.environment == metadata.environment
            && self.platform_target == metadata.platform_target
            && self.adapters == metadata.adapters
            && self.capabilities == metadata.capabilities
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
    catalog_digest: EvidenceDigest,
}

#[derive(Debug)]
pub struct ReviewedFeatureExecution {
    root: PathBuf,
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

    #[must_use]
    pub fn catalog_digest(&self) -> &EvidenceDigest {
        &self.catalog_digest
    }

    pub(crate) fn repository_root(&self) -> &Path {
        &self.repository_root
    }

    pub(crate) fn snapshot(&self) -> &FeatureCorpusSnapshot {
        &self.snapshot
    }

    pub fn catalog(&self) -> &ScenarioCatalog {
        &self.catalog
    }

    pub(crate) fn evidence_authority(
        &self,
        execution_id: &ScenarioExecutionId,
    ) -> Result<ScenarioEvidenceAuthority, String> {
        let metadata = self
            .metadata
            .iter()
            .find(|metadata| metadata.scenario_id == *execution_id.scenario_id())
            .ok_or_else(|| {
                format!(
                    "execution identity `{execution_id}` is absent from the reviewed feature corpus"
                )
            })?;
        if !metadata.execution_ids().contains(execution_id) {
            return Err(format!(
                "execution identity `{execution_id}` is absent from reviewed scenario `{}`",
                metadata.scenario_id
            ));
        }
        let entry = self
            .catalog
            .entries
            .iter()
            .find(|entry| entry.scenario_id() == execution_id.scenario_id())
            .ok_or_else(|| {
                format!("execution identity `{execution_id}` is absent from the reviewed catalog")
            })?;
        let source = self.snapshot.source(&metadata.source_path).ok_or_else(|| {
            format!(
                "execution identity `{execution_id}` source is absent from the reviewed snapshot"
            )
        })?;
        let source_path = source
            .source_path
            .strip_prefix(&self.repository_root)
            .map_err(|_| {
                format!(
                    "execution identity `{execution_id}` source is outside the reviewed repository"
                )
            })?;
        entry.evidence_authority(
            execution_id.clone(),
            metadata,
            source_path,
            &source.content_digest,
            self.digest(),
        )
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
        let mut oracle_ids = BTreeSet::new();
        let mut negative_control_ids = BTreeSet::new();
        let mut mutation_ids = BTreeSet::new();
        for entry in &entries {
            authority_validation::validate_oracle_authority(entry)?;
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
            if entry.evidence_id() != entry.evidence_policy.evidence_id() {
                return Err(format!(
                    "scenario `{}` binds evidence ID `{}` but its evidence policy declares `{}`",
                    entry.scenario_id(),
                    entry.evidence_id(),
                    entry.evidence_policy.evidence_id()
                ));
            }
            if !oracle_ids.insert(entry.evidence_policy.oracle_id()) {
                return Err(format!(
                    "scenario catalog contains duplicate oracle ID `{}`",
                    entry.evidence_policy.oracle_id()
                ));
            }
            for binding in entry.evidence_policy.negative_control_bindings() {
                let control = binding.negative_control();
                if !negative_control_ids.insert(&control.id) {
                    return Err(format!(
                        "scenario catalog contains duplicate negative-control ID `{}`",
                        control.id
                    ));
                }
                if !mutation_ids.insert(&control.mutation_id) {
                    return Err(format!(
                        "scenario catalog contains duplicate mutation ID `{}`",
                        control.mutation_id
                    ));
                }
            }
            if entry.criticality == RequirementCriticality::Critical {
                if !entry.oracle_independence.is_independent() {
                    return Err(format!(
                        "critical scenario `{}` requires an independent oracle",
                        entry.scenario_id()
                    ));
                }
                if !authority_validation::oracle_class_qualifies_critical(entry.oracle_class) {
                    return Err(format!(
                        "critical scenario `{}` uses oracle class `{}` that cannot \
                         qualify critical evidence",
                        entry.scenario_id(),
                        entry.oracle_class.as_str()
                    ));
                }
                if entry.evidence_policy.negative_control_bindings().is_empty() {
                    return Err(format!(
                        "critical scenario `{}` requires a negative control linked to \
                         oracle `{}`",
                        entry.scenario_id(),
                        entry.evidence_policy.oracle_id()
                    ));
                }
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
            let location = authority_validation::metadata_location(scenario);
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
        let catalog_digest = reviewed_catalog_digest(&repository_root, &snapshot, &metadata, self)?;
        Ok(ReviewedFeatureCorpus {
            repository_root,
            snapshot,
            metadata,
            catalog: self.clone(),
            catalog_digest,
        })
    }

    pub(crate) fn audit_evidence_policy(
        &self,
        scenario_id: &GherkinScenarioId,
    ) -> Option<&ScenarioEvidencePolicy> {
        self.entries
            .iter()
            .find(|entry| entry.scenario_id() == scenario_id)
            .map(ScenarioCatalogEntry::audit_evidence_policy)
    }
}
