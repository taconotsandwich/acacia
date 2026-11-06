use std::{collections::BTreeSet, path::PathBuf};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, NegativeControlId, OracleClass, OracleId,
    OracleIndependence, RequirementCriticality, RequirementId, RunIdentity,
};

use crate::evidence::ObservationId;
use crate::{
    AcceptanceEnvironment, ClockControl, ExecutionTarget, FixtureSourceKind, PlatformTarget,
    RandomnessControl, ScenarioAdapter, ScenarioCapability, ScenarioExecutionId,
};

use super::{
    ManualJudgment, ManualJudgmentArtifact, ManualReviewerIdentityBasis, wire::ManualWireDocument,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManualQualificationSubject {
    pub(crate) target: ExecutionTarget,
    pub(crate) closed_catalog_digest: EvidenceDigest,
    pub(crate) feature_corpus_digest: EvidenceDigest,
    pub(crate) fixture_inventory_digest: EvidenceDigest,
    pub(crate) repository_revision: String,
    pub(crate) subject_digest: EvidenceDigest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManualQualificationReview {
    pub(crate) reviewer_identity: String,
    pub(crate) identity_basis: ManualReviewerIdentityBasis,
    pub(crate) procedure: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManualQualificationMetadata {
    pub(crate) execution_id: ScenarioExecutionId,
    pub(crate) case_row_ordinal: Option<u64>,
    pub(crate) reviewed_source_path: PathBuf,
    pub(crate) source_line: u64,
    pub(crate) feature: String,
    pub(crate) scenario: String,
    pub(crate) requirement_id: RequirementId,
    pub(crate) criticality: RequirementCriticality,
    pub(crate) oracle_class: OracleClass,
    pub(crate) oracle_independence: OracleIndependence,
    pub(crate) environment: AcceptanceEnvironment,
    pub(crate) platform_target: Option<PlatformTarget>,
    pub(crate) clock: ClockControl,
    pub(crate) randomness: RandomnessControl,
    pub(crate) adapters: BTreeSet<ScenarioAdapter>,
    pub(crate) capabilities: BTreeSet<ScenarioCapability>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManualQualificationAuthority {
    pub(crate) evidence_id: EvidenceDefinitionId,
    pub(crate) oracle_id: OracleId,
    pub(crate) oracle_observation_ids: Vec<ObservationId>,
    pub(crate) negative_control_ids: Vec<NegativeControlId>,
    pub(crate) catalog_digest: EvidenceDigest,
    pub(crate) policy_digest: EvidenceDigest,
    pub(crate) review_status: crate::ScenarioReviewStatus,
    pub(crate) reviewed_source_digest: EvidenceDigest,
    pub(crate) feature_corpus_digest: EvidenceDigest,
    pub(crate) fixture_inventory_digest: EvidenceDigest,
    pub(crate) authority_digest: EvidenceDigest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManualQualificationFixtureFile {
    pub(crate) relative_path: String,
    pub(crate) permission_mode: u32,
    pub(crate) byte_length: u64,
    pub(crate) content_digest: EvidenceDigest,
    pub(crate) contents: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManualQualificationFixture {
    pub(crate) name: String,
    pub(crate) source_kind: FixtureSourceKind,
    pub(crate) content_digest: EvidenceDigest,
    pub(crate) files: Vec<ManualQualificationFixtureFile>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManualQualificationScenario {
    pub(crate) scenario_digest: EvidenceDigest,
    pub(crate) metadata: ManualQualificationMetadata,
    pub(crate) authority: ManualQualificationAuthority,
    pub(crate) fixture: ManualQualificationFixture,
    pub(crate) judgment: ManualJudgment,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ManualQualificationCounts {
    pub(crate) selected: u64,
    pub(crate) conforms: u64,
    pub(crate) does_not_conform: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ManualQualificationProjection {
    pub(crate) subject: ManualQualificationSubject,
    pub(crate) review: ManualQualificationReview,
    pub(crate) artifact: ManualJudgmentArtifact,
    pub(crate) scenarios: Vec<ManualQualificationScenario>,
    pub(crate) counts: ManualQualificationCounts,
    pub(crate) run: RunIdentity,
    pub(crate) payload_digest: EvidenceDigest,
    pub(crate) binding_run_digest: EvidenceDigest,
    pub(crate) binding_digest: EvidenceDigest,
}

impl ManualQualificationProjection {
    pub(super) fn from_document(document: &ManualWireDocument) -> Result<Self, String> {
        document.semantic_projection()
    }

    #[must_use]
    pub(crate) fn is_success(&self) -> bool {
        self.counts.selected > 0 && self.counts.does_not_conform == 0
    }
}
