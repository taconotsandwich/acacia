use std::path::{Component, Path, PathBuf};

use acacia_validation::{EvidenceDigest, OracleIndependence, RequirementCriticality};

use super::{ScenarioCatalogEntry, ScenarioEvidencePolicy, ScenarioReviewStatus};
use crate::{ScenarioExecutionId, ScenarioMetadata};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ScenarioEvidenceAuthority {
    execution_id: ScenarioExecutionId,
    metadata: ScenarioMetadata,
    policy: ScenarioEvidencePolicy,
    review_status: ScenarioReviewStatus,
    reviewed_source_path: PathBuf,
    reviewed_source_digest: EvidenceDigest,
    feature_corpus_digest: EvidenceDigest,
    digest: EvidenceDigest,
}

impl ScenarioEvidenceAuthority {
    pub(super) fn from_catalog_entry(
        entry: &ScenarioCatalogEntry,
        execution_id: ScenarioExecutionId,
        metadata: &ScenarioMetadata,
        reviewed_source_path: &Path,
        reviewed_source_digest: &EvidenceDigest,
        corpus_digest: &EvidenceDigest,
    ) -> Result<Self, String> {
        if !metadata.execution_ids().contains(&execution_id) {
            return Err(format!(
                "execution identity `{execution_id}` is absent from metadata for scenario `{}`",
                metadata.scenario_id
            ));
        }
        if !entry.matches_metadata(metadata) {
            return Err(format!(
                "execution identity `{execution_id}` metadata differs from its closed catalog entry"
            ));
        }
        match (
            entry.review_status,
            entry.reviewed_source_path.as_deref(),
            entry.reviewed_source_digest.as_ref(),
        ) {
            (ScenarioReviewStatus::Approved, Some(path), Some(digest))
            | (ScenarioReviewStatus::Disputed, Some(path), Some(digest)) => {
                if path != reviewed_source_path || digest != reviewed_source_digest {
                    return Err(
                        "scenario evidence authority source differs from its catalog review"
                            .to_owned(),
                    );
                }
            }
            (ScenarioReviewStatus::Approved, _, _) => {
                return Err(
                    "approved scenario evidence authority requires a catalog-reviewed source"
                        .to_owned(),
                );
            }
            (ScenarioReviewStatus::Disputed, None, None) => {}
            (ScenarioReviewStatus::Disputed, _, _) => {
                return Err(
                    "disputed scenario evidence authority has a partial catalog source binding"
                        .to_owned(),
                );
            }
        }
        let reviewed_source_path_text = canonical_source_path(reviewed_source_path)?;
        let digest = authority_digest(
            &execution_id,
            metadata,
            &entry.evidence_policy,
            entry.review_status,
            &reviewed_source_path_text,
            reviewed_source_digest,
            corpus_digest,
        );
        Ok(Self {
            execution_id,
            metadata: metadata.clone(),
            policy: entry.evidence_policy.clone(),
            review_status: entry.review_status,
            reviewed_source_path: PathBuf::from(reviewed_source_path_text),
            reviewed_source_digest: reviewed_source_digest.clone(),
            feature_corpus_digest: corpus_digest.clone(),
            digest,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(
        execution_id: ScenarioExecutionId,
        metadata: ScenarioMetadata,
        policy: ScenarioEvidencePolicy,
        review_status: ScenarioReviewStatus,
    ) -> Self {
        assert!(
            metadata.execution_ids().contains(&execution_id),
            "test evidence authority must bind an execution declared by its metadata"
        );
        let reviewed_source_path = format!(
            "test-fixtures/{}",
            metadata
                .source_path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("scenario.feature")
        );
        let reviewed_source_digest = EvidenceDigest::from_bytes(
            format!(
                "{}:{}:{}:{}",
                reviewed_source_path, metadata.source_line, metadata.feature, metadata.scenario
            )
            .as_bytes(),
        );
        let corpus_digest = EvidenceDigest::from_bytes(b"test reviewed feature corpus");
        let digest = authority_digest(
            &execution_id,
            &metadata,
            &policy,
            review_status,
            &reviewed_source_path,
            &reviewed_source_digest,
            &corpus_digest,
        );
        Self {
            execution_id,
            metadata,
            policy,
            review_status,
            reviewed_source_path: PathBuf::from(reviewed_source_path),
            reviewed_source_digest,
            feature_corpus_digest: corpus_digest,
            digest,
        }
    }

    #[must_use]
    pub(crate) const fn execution_id(&self) -> &ScenarioExecutionId {
        &self.execution_id
    }

    #[must_use]
    pub(crate) const fn metadata(&self) -> &ScenarioMetadata {
        &self.metadata
    }

    #[must_use]
    pub(crate) const fn policy(&self) -> &ScenarioEvidencePolicy {
        &self.policy
    }

    #[must_use]
    pub(crate) const fn review_status(&self) -> ScenarioReviewStatus {
        self.review_status
    }

    #[must_use]
    pub(crate) fn reviewed_source_path(&self) -> &Path {
        &self.reviewed_source_path
    }

    #[must_use]
    pub(crate) const fn reviewed_source_digest(&self) -> &EvidenceDigest {
        &self.reviewed_source_digest
    }

    #[must_use]
    pub(crate) const fn feature_corpus_digest(&self) -> &EvidenceDigest {
        &self.feature_corpus_digest
    }

    #[must_use]
    pub(crate) const fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }
}

fn canonical_source_path(path: &Path) -> Result<String, String> {
    let components = path
        .components()
        .map(|component| match component {
            Component::Normal(value) => value.to_str().map(str::to_owned).ok_or_else(|| {
                "scenario evidence authority requires a UTF-8 reviewed source path".to_owned()
            }),
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => Err(
                "scenario evidence authority requires a canonical relative source path".to_owned(),
            ),
        })
        .collect::<Result<Vec<_>, _>>()?;
    if components.is_empty() {
        return Err(
            "scenario evidence authority requires a nonempty reviewed source path".to_owned(),
        );
    }
    Ok(components.join("/"))
}

fn authority_digest(
    execution_id: &ScenarioExecutionId,
    metadata: &ScenarioMetadata,
    policy: &ScenarioEvidencePolicy,
    review_status: ScenarioReviewStatus,
    reviewed_source_path: &str,
    reviewed_source_digest: &EvidenceDigest,
    corpus_digest: &EvidenceDigest,
) -> EvidenceDigest {
    let mut encoded = Vec::new();
    push_text(&mut encoded, "acacia-scenario-evidence-authority");
    push_text(&mut encoded, execution_id.scenario_id().as_str());
    push_text(
        &mut encoded,
        execution_id
            .case_id()
            .map_or("", |case_id| case_id.as_str()),
    );
    push_text(&mut encoded, metadata.requirement_id.as_str());
    push_text(&mut encoded, criticality_name(metadata.criticality));
    push_text(&mut encoded, metadata.oracle_class.as_str());
    push_text(
        &mut encoded,
        independence_name(metadata.oracle_independence),
    );
    push_text(&mut encoded, metadata.automation.as_str());
    push_text(&mut encoded, &metadata.clock.evidence_field());
    push_text(&mut encoded, &metadata.randomness.evidence_field());
    push_text(&mut encoded, metadata.environment.as_str());
    push_text(
        &mut encoded,
        metadata
            .platform_target
            .map_or("", crate::PlatformTarget::as_str),
    );
    push_count(&mut encoded, metadata.adapters.len());
    for adapter in &metadata.adapters {
        push_text(&mut encoded, adapter.as_str());
    }
    push_count(&mut encoded, metadata.capabilities.len());
    for capability in &metadata.capabilities {
        push_text(&mut encoded, capability.as_str());
    }
    push_text(&mut encoded, policy.digest().as_str());
    push_text(&mut encoded, review_status.as_str());
    push_text(&mut encoded, reviewed_source_path);
    push_text(&mut encoded, reviewed_source_digest.as_str());
    push_text(&mut encoded, corpus_digest.as_str());
    EvidenceDigest::from_bytes(&encoded)
}

const fn criticality_name(criticality: RequirementCriticality) -> &'static str {
    match criticality {
        RequirementCriticality::Advisory => "advisory",
        RequirementCriticality::Required => "required",
        RequirementCriticality::Critical => "critical",
    }
}

const fn independence_name(independence: OracleIndependence) -> &'static str {
    match independence {
        OracleIndependence::ImplementationCoupled => "implementation-coupled",
        OracleIndependence::IndependentlyDerived => "independently-derived",
        OracleIndependence::ExternalAuthority => "external-authority",
        OracleIndependence::IndependentHumanJudgment => "independent-human-judgment",
    }
}

fn push_count(encoded: &mut Vec<u8>, count: usize) {
    encoded.extend_from_slice(&(count as u64).to_be_bytes());
}

fn push_text(encoded: &mut Vec<u8>, value: &str) {
    push_count(encoded, value.len());
    encoded.extend_from_slice(value.as_bytes());
}
