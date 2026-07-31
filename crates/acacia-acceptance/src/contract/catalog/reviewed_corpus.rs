use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_validation::EvidenceDigest;

use super::{
    ReviewedFeatureExecution, ScenarioCatalog, ScenarioEvidenceAuthority, ScenarioExecutionId,
    ScenarioMetadata,
};
use crate::feature_identity::FeatureCorpusSnapshot;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewedFeatureCorpus {
    repository_root: PathBuf,
    snapshot: FeatureCorpusSnapshot,
    metadata: Vec<ScenarioMetadata>,
    catalog: ScenarioCatalog,
    catalog_digest: EvidenceDigest,
}

impl ReviewedFeatureCorpus {
    pub(super) fn new(
        repository_root: PathBuf,
        snapshot: FeatureCorpusSnapshot,
        metadata: Vec<ScenarioMetadata>,
        catalog: ScenarioCatalog,
        catalog_digest: EvidenceDigest,
    ) -> Self {
        Self {
            repository_root,
            snapshot,
            metadata,
            catalog,
            catalog_digest,
        }
    }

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
        let execution = ReviewedFeatureExecution::new(root);
        for source in self.snapshot.sources() {
            let relative = source.source_path.strip_prefix(&inventory).map_err(|_| {
                format!(
                    "reviewed source {} is outside trusted inventory {}",
                    source.source_path.display(),
                    inventory.display()
                )
            })?;
            let destination = execution.path().join(relative);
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
