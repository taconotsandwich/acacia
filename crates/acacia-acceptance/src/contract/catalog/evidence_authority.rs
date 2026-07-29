use acacia_validation::{EvidenceDigest, OracleIndependence, RequirementCriticality};

use super::{ScenarioCatalogEntry, ScenarioEvidencePolicy, ScenarioReviewStatus};
use crate::{ScenarioExecutionId, ScenarioMetadata};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ScenarioEvidenceAuthority {
    execution_id: ScenarioExecutionId,
    metadata: ScenarioMetadata,
    policy: ScenarioEvidencePolicy,
    review_status: ScenarioReviewStatus,
    digest: EvidenceDigest,
}

impl ScenarioEvidenceAuthority {
    pub(super) fn from_catalog_entry(
        entry: &ScenarioCatalogEntry,
        execution_id: ScenarioExecutionId,
        metadata: &ScenarioMetadata,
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
        let reviewed_source_path = entry
            .reviewed_source_path
            .as_deref()
            .ok_or_else(|| {
                "scenario evidence authority requires a reviewed source path".to_owned()
            })?
            .to_str()
            .ok_or_else(|| {
                "scenario evidence authority requires a UTF-8 reviewed source path".to_owned()
            })?;
        let reviewed_source_digest = entry.reviewed_source_digest.as_ref().ok_or_else(|| {
            "scenario evidence authority requires a reviewed source digest".to_owned()
        })?;
        let digest = authority_digest(
            &execution_id,
            metadata,
            &entry.evidence_policy,
            entry.review_status,
            reviewed_source_path,
            reviewed_source_digest,
            corpus_digest,
        );
        Ok(Self {
            execution_id,
            metadata: metadata.clone(),
            policy: entry.evidence_policy.clone(),
            review_status: entry.review_status,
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
        let reviewed_source_path = metadata.source_path.to_string_lossy();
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
    pub(crate) const fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }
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
