use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{EvidenceDigest, RunIdentity, RunProvenance};

use crate::{
    ExecutionTarget, FixtureIdentity, ReviewedFeatureCorpus, ScenarioExecutionId,
    ScenarioReviewStatus,
};

mod authority;
mod projection;
mod wire;

use authority::{validate_payload_inputs, validate_provenance_authority};
pub(crate) use projection::{ManualQualificationProjection, ManualQualificationScenario};
use wire::ManualWireDocument;

pub const MANUAL_EVIDENCE_MEDIA_TYPE: &str =
    "application/vnd.acacia.acceptance.manual-evidence+ndjson";

pub(crate) fn manual_subject_digest(
    target: ExecutionTarget,
    catalog_digest: &EvidenceDigest,
    feature_corpus_digest: &EvidenceDigest,
    fixture_inventory_digest: &EvidenceDigest,
    repository_revision: &str,
) -> EvidenceDigest {
    let mut encoded = Vec::new();
    for value in [
        b"acacia-manual-evidence-subject".as_slice(),
        target.automation().as_str().as_bytes(),
        target.environment().as_str().as_bytes(),
        target
            .platform_target()
            .map_or("-", crate::PlatformTarget::as_str)
            .as_bytes(),
        catalog_digest.as_str().as_bytes(),
        feature_corpus_digest.as_str().as_bytes(),
        fixture_inventory_digest.as_str().as_bytes(),
        repository_revision.as_bytes(),
    ] {
        encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
        encoded.extend_from_slice(value);
    }
    EvidenceDigest::from_bytes(&encoded)
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ManualJudgment {
    Conforms,
    DoesNotConform,
}

impl ManualJudgment {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Conforms => "conforms",
            Self::DoesNotConform => "does-not-conform",
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ManualScenarioJudgment {
    execution_id: ScenarioExecutionId,
    judgment: ManualJudgment,
}

impl ManualScenarioJudgment {
    #[must_use]
    pub const fn new(execution_id: ScenarioExecutionId, judgment: ManualJudgment) -> Self {
        Self {
            execution_id,
            judgment,
        }
    }

    #[must_use]
    pub const fn execution_id(&self) -> &ScenarioExecutionId {
        &self.execution_id
    }

    #[must_use]
    pub const fn judgment(&self) -> ManualJudgment {
        self.judgment
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManualReviewerIdentityBasis {
    AssertedProvenance,
}

impl ManualReviewerIdentityBasis {
    #[must_use]
    pub const fn is_cryptographically_authenticated(self) -> bool {
        false
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManualJudgmentArtifact {
    pub(super) locator: String,
    pub(super) media_type: String,
    pub(super) content: Vec<u8>,
    pub(super) content_digest: EvidenceDigest,
}

impl ManualJudgmentArtifact {
    #[must_use]
    pub fn locator(&self) -> &str {
        &self.locator
    }

    #[must_use]
    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    #[must_use]
    pub fn content(&self) -> &[u8] {
        &self.content
    }

    #[must_use]
    pub const fn content_digest(&self) -> &EvidenceDigest {
        &self.content_digest
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ManualJudgmentSummary {
    selected: u64,
    conforms: u64,
    does_not_conform: u64,
}

impl ManualJudgmentSummary {
    #[must_use]
    pub const fn selected(self) -> u64 {
        self.selected
    }

    #[must_use]
    pub const fn conforms(self) -> u64 {
        self.conforms
    }

    #[must_use]
    pub const fn does_not_conform(self) -> u64 {
        self.does_not_conform
    }
}

#[derive(Clone, Copy)]
pub(super) struct ManualPayloadInput<'a> {
    pub(super) reviewed: &'a ReviewedFeatureCorpus,
    pub(super) fixtures: &'a BTreeMap<String, FixtureIdentity>,
    pub(super) target: ExecutionTarget,
    pub(super) judgments: &'a [ManualScenarioJudgment],
    pub(super) repository_revision: &'a str,
    pub(super) reviewer_identity: &'a str,
    pub(super) procedure: &'a str,
    pub(super) artifact_locator: &'a str,
    pub(super) artifact_media_type: &'a str,
    pub(super) artifact_content: &'a [u8],
    pub(super) artifact_digest: &'a EvidenceDigest,
}

#[derive(Clone, Copy)]
pub(super) struct ManualRunInput<'a> {
    pub(super) invocation_id: &'a str,
    pub(super) executor: &'a str,
    pub(super) environment: &'a str,
    pub(super) provenance: &'a RunProvenance,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ManualEvidenceQualificationView<'a> {
    pub(crate) canonical_bytes: &'a [u8],
    pub(crate) evidence: &'a ManualQualificationProjection,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManualEvidenceSubmission {
    document: ManualWireDocument,
    encoded: Vec<u8>,
    projection: ManualQualificationProjection,
    judgments: Vec<ManualScenarioJudgment>,
}

impl ManualEvidenceSubmission {
    #[allow(clippy::too_many_arguments)]
    pub fn canonical_payload_digest(
        reviewed: &ReviewedFeatureCorpus,
        fixtures: &BTreeMap<String, FixtureIdentity>,
        target: ExecutionTarget,
        judgments: &[ManualScenarioJudgment],
        repository_revision: &str,
        reviewer_identity: &str,
        procedure: &str,
        artifact_locator: &str,
        artifact_media_type: &str,
        artifact_content: &[u8],
        artifact_digest: &EvidenceDigest,
    ) -> Result<EvidenceDigest, String> {
        let mut judgments = judgments.to_vec();
        validate_payload_inputs(
            reviewed,
            fixtures,
            target,
            &mut judgments,
            repository_revision,
            reviewer_identity,
            procedure,
            artifact_locator,
            artifact_media_type,
            artifact_content,
            artifact_digest,
        )?;
        ManualWireDocument::payload_digest(ManualPayloadInput {
            reviewed,
            fixtures,
            target,
            judgments: &judgments,
            repository_revision,
            reviewer_identity,
            procedure,
            artifact_locator,
            artifact_media_type,
            artifact_content,
            artifact_digest,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        reviewed: &ReviewedFeatureCorpus,
        fixtures: &BTreeMap<String, FixtureIdentity>,
        target: ExecutionTarget,
        mut judgments: Vec<ManualScenarioJudgment>,
        repository_revision: impl Into<String>,
        reviewer_identity: impl Into<String>,
        procedure: impl Into<String>,
        artifact_locator: impl Into<String>,
        artifact_media_type: impl Into<String>,
        artifact_content: impl Into<Vec<u8>>,
        artifact_digest: EvidenceDigest,
        invocation_id: impl Into<String>,
        executor: impl Into<String>,
        environment: impl Into<String>,
        provenance: RunProvenance,
    ) -> Result<Self, String> {
        let repository_revision = repository_revision.into();
        let reviewer_identity = reviewer_identity.into();
        let procedure = procedure.into();
        let artifact_locator = artifact_locator.into();
        let artifact_media_type = artifact_media_type.into();
        let artifact_content = artifact_content.into();
        let invocation_id = invocation_id.into();
        let executor = executor.into();
        let environment = environment.into();
        validate_payload_inputs(
            reviewed,
            fixtures,
            target,
            &mut judgments,
            &repository_revision,
            &reviewer_identity,
            &procedure,
            &artifact_locator,
            &artifact_media_type,
            &artifact_content,
            &artifact_digest,
        )?;
        let payload_input = ManualPayloadInput {
            reviewed,
            fixtures,
            target,
            judgments: &judgments,
            repository_revision: &repository_revision,
            reviewer_identity: &reviewer_identity,
            procedure: &procedure,
            artifact_locator: &artifact_locator,
            artifact_media_type: &artifact_media_type,
            artifact_content: &artifact_content,
            artifact_digest: &artifact_digest,
        };
        let payload_digest = ManualWireDocument::payload_digest(payload_input)?;
        validate_provenance_authority(
            reviewed,
            fixtures,
            target,
            &repository_revision,
            &payload_digest,
            &provenance,
        )?;
        let run_input = ManualRunInput {
            invocation_id: &invocation_id,
            executor: &executor,
            environment: &environment,
            provenance: &provenance,
        };
        let document = ManualWireDocument::from_reviewed(payload_input, run_input)?;
        let encoded = document.encode()?;
        let projection = ManualQualificationProjection::from_document(&document)?;
        Ok(Self {
            document,
            encoded,
            projection,
            judgments,
        })
    }

    pub fn parse(source: &[u8]) -> Result<Self, String> {
        let document = ManualWireDocument::parse(source)?;
        let encoded = document.encode()?;
        if encoded != source {
            return Err("canonical manual evidence changed bytes during validation".to_owned());
        }
        let projection = ManualQualificationProjection::from_document(&document)?;
        let judgments = projection
            .scenarios
            .iter()
            .map(|scenario| {
                ManualScenarioJudgment::new(
                    scenario.metadata.execution_id.clone(),
                    scenario.judgment,
                )
            })
            .collect();
        Ok(Self {
            document,
            encoded,
            projection,
            judgments,
        })
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        self.encoded.clone()
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.encoded
    }

    #[must_use]
    pub const fn target(&self) -> ExecutionTarget {
        self.projection.subject.target
    }

    #[must_use]
    pub fn repository_revision(&self) -> &str {
        &self.projection.subject.repository_revision
    }

    #[must_use]
    pub fn reviewer_identity(&self) -> &str {
        &self.projection.review.reviewer_identity
    }

    #[must_use]
    pub const fn reviewer_identity_basis(&self) -> ManualReviewerIdentityBasis {
        self.projection.review.identity_basis
    }

    #[must_use]
    pub fn procedure(&self) -> &str {
        &self.projection.review.procedure
    }

    #[must_use]
    pub const fn judgment_artifact(&self) -> &ManualJudgmentArtifact {
        &self.projection.artifact
    }

    #[must_use]
    pub fn judgments(&self) -> &[ManualScenarioJudgment] {
        &self.judgments
    }

    #[must_use]
    pub const fn run(&self) -> &RunIdentity {
        &self.projection.run
    }

    #[must_use]
    pub const fn payload_digest(&self) -> &EvidenceDigest {
        &self.projection.payload_digest
    }

    #[must_use]
    pub const fn binding_digest(&self) -> &EvidenceDigest {
        &self.projection.binding_digest
    }

    #[must_use]
    pub const fn catalog_digest(&self) -> &EvidenceDigest {
        &self.projection.subject.closed_catalog_digest
    }

    #[must_use]
    pub const fn feature_corpus_digest(&self) -> &EvidenceDigest {
        &self.projection.subject.feature_corpus_digest
    }

    #[must_use]
    pub const fn fixture_inventory_digest(&self) -> &EvidenceDigest {
        &self.projection.subject.fixture_inventory_digest
    }

    #[must_use]
    pub const fn summary(&self) -> ManualJudgmentSummary {
        ManualJudgmentSummary {
            selected: self.projection.counts.selected,
            conforms: self.projection.counts.conforms,
            does_not_conform: self.projection.counts.does_not_conform,
        }
    }

    #[must_use]
    pub fn is_success(&self) -> bool {
        self.projection.is_success()
    }

    #[must_use]
    pub(crate) fn qualification_view(&self) -> ManualEvidenceQualificationView<'_> {
        ManualEvidenceQualificationView {
            canonical_bytes: &self.encoded,
            evidence: &self.projection,
        }
    }

    #[cfg(test)]
    pub(crate) fn synthesize_outline_cases_for_wire_test(&self) -> Result<Vec<u8>, String> {
        self.document.synthesize_outline_cases()
    }
}

fn target_execution_ids(
    reviewed: &ReviewedFeatureCorpus,
    target: ExecutionTarget,
) -> Result<Vec<ScenarioExecutionId>, String> {
    let execution_ids = reviewed
        .metadata()
        .iter()
        .filter(|metadata| target.matches(metadata))
        .flat_map(|metadata| metadata.execution_ids())
        .collect::<BTreeSet<_>>();
    if execution_ids.is_empty() {
        return Err(format!(
            "manual target `{target}` contains no reviewed executions"
        ));
    }
    Ok(execution_ids.into_iter().collect())
}

fn reject_disputed_target(
    reviewed: &ReviewedFeatureCorpus,
    target: ExecutionTarget,
) -> Result<(), String> {
    let disputed = reviewed
        .metadata()
        .iter()
        .filter(|metadata| target.matches(metadata))
        .filter(|metadata| {
            reviewed
                .catalog()
                .entries()
                .iter()
                .find(|entry| entry.scenario_id() == &metadata.scenario_id)
                .is_some_and(|entry| entry.review_status() == ScenarioReviewStatus::Disputed)
        })
        .map(|metadata| metadata.scenario_id.as_str())
        .collect::<Vec<_>>();
    if disputed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "manual target `{target}` contains disputed contracts that human judgments cannot \
             resolve: {disputed:?}"
        ))
    }
}

fn require_exact_fixture_inventory(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
) -> Result<(), String> {
    let expected = reviewed
        .metadata()
        .iter()
        .map(|metadata| metadata.scenario_id.as_str())
        .collect::<BTreeSet<_>>();
    let actual = fixtures.keys().map(String::as_str).collect::<BTreeSet<_>>();
    if expected != actual {
        return Err(format!(
            "manual fixture inventory differs from the closed feature corpus; missing={:?}, \
             unexpected={:?}",
            expected.difference(&actual).collect::<Vec<_>>(),
            actual.difference(&expected).collect::<Vec<_>>()
        ));
    }
    crate::fixture_inventory_digest(fixtures)
        .map(|_| ())
        .map_err(|error| format!("invalid manual fixture inventory: {error}"))
}

fn require_nonblank(value: &str, field: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        Err(format!("{field} must not be blank"))
    } else {
        Ok(())
    }
}
