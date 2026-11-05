use acacia_validation::{EvidenceDigest, RunIdentity, RunProvenance};

use super::{AutomatedEvidenceReport, format::CanonicalWireDocument};
use crate::{ExecutionTarget, PlatformTarget};

pub(crate) use super::format::{
    AutomatedQualificationProjection, QualificationMutationSource, QualificationNegativeControl,
    QualificationObservationContract, QualificationRun, QualificationScenario,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AutomatedRunSubject {
    target: ExecutionTarget,
    executable_digest: EvidenceDigest,
    feature_corpus_digest: EvidenceDigest,
    fixture_inventory_digest: EvidenceDigest,
    repository_revision: String,
}

impl AutomatedRunSubject {
    #[must_use]
    pub(crate) fn new(
        target: ExecutionTarget,
        executable_digest: EvidenceDigest,
        feature_corpus_digest: EvidenceDigest,
        fixture_inventory_digest: EvidenceDigest,
        repository_revision: impl Into<String>,
    ) -> Self {
        Self {
            target,
            executable_digest,
            feature_corpus_digest,
            fixture_inventory_digest,
            repository_revision: repository_revision.into(),
        }
    }

    #[must_use]
    pub const fn target(&self) -> ExecutionTarget {
        self.target
    }

    #[must_use]
    pub const fn executable_digest(&self) -> &EvidenceDigest {
        &self.executable_digest
    }

    #[must_use]
    pub const fn feature_corpus_digest(&self) -> &EvidenceDigest {
        &self.feature_corpus_digest
    }

    #[must_use]
    pub const fn fixture_inventory_digest(&self) -> &EvidenceDigest {
        &self.fixture_inventory_digest
    }

    #[must_use]
    pub fn repository_revision(&self) -> &str {
        &self.repository_revision
    }

    #[must_use]
    pub fn digest(&self) -> EvidenceDigest {
        let mut encoded = Vec::new();
        for value in [
            b"acacia-automated-run-subject".as_slice(),
            self.target.automation().as_str().as_bytes(),
            self.target.environment().as_str().as_bytes(),
            self.target
                .platform_target()
                .map_or("-", PlatformTarget::as_str)
                .as_bytes(),
            self.executable_digest.as_str().as_bytes(),
            self.feature_corpus_digest.as_str().as_bytes(),
            self.fixture_inventory_digest.as_str().as_bytes(),
            self.repository_revision.as_bytes(),
        ] {
            encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
            encoded.extend_from_slice(value);
        }
        EvidenceDigest::from_bytes(&encoded)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AutomatedRunAuthority {
    subject: AutomatedRunSubject,
    run: RunIdentity,
}

impl AutomatedRunAuthority {
    pub(crate) fn new(subject: AutomatedRunSubject, run: RunIdentity) -> Self {
        Self { subject, run }
    }

    pub const fn subject(&self) -> &AutomatedRunSubject {
        &self.subject
    }

    pub const fn run(&self) -> &RunIdentity {
        &self.run
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AutomatedEvidenceRunView<'a> {
    run: &'a QualificationRun,
}

impl AutomatedEvidenceRunView<'_> {
    #[must_use]
    pub const fn id(&self) -> &EvidenceDigest {
        &self.run.run_digest
    }

    #[must_use]
    pub fn invocation_id(&self) -> &str {
        &self.run.invocation_id
    }

    #[must_use]
    pub const fn subject_digest(&self) -> &EvidenceDigest {
        &self.run.payload_digest
    }

    #[must_use]
    pub fn executor(&self) -> &str {
        &self.run.executor
    }

    #[must_use]
    pub fn environment(&self) -> &str {
        &self.run.environment
    }

    #[must_use]
    pub const fn provenance(&self) -> &RunProvenance {
        &self.run.provenance
    }

    #[must_use]
    pub fn matches_identity(&self, identity: &RunIdentity) -> bool {
        self.run.matches_identity(identity)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AutomatedEvidenceQualificationView<'a> {
    pub(crate) canonical_bytes: &'a [u8],
    pub(crate) evidence: &'a AutomatedQualificationProjection,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AutomatedEvidenceEnvelope {
    document: CanonicalWireDocument,
    encoded: Vec<u8>,
    projection: AutomatedQualificationProjection,
}

impl AutomatedEvidenceEnvelope {
    pub(crate) fn new(
        report: AutomatedEvidenceReport,
        run: RunIdentity,
        subject: AutomatedRunSubject,
    ) -> Result<Self, String> {
        let document = CanonicalWireDocument::from_runtime(&report, &subject, &run)
            .map_err(|error| error.to_string())?;
        let encoded = document.encode().map_err(|error| error.to_string())?;
        let projection = document
            .qualification_projection()
            .map_err(|error| error.to_string())?;
        let encoded_run = AutomatedEvidenceRunView {
            run: &projection.run,
        };
        if !encoded_run.matches_identity(&run) {
            return Err("canonical document changed its supplied run identity".to_owned());
        }
        Ok(Self {
            document,
            encoded,
            projection,
        })
    }

    pub fn from_authority(
        report: AutomatedEvidenceReport,
        authority: &AutomatedRunAuthority,
    ) -> Result<Self, String> {
        Self::new(report, authority.run().clone(), authority.subject().clone())
    }

    pub fn parse(source: &[u8]) -> Result<Self, String> {
        let document = CanonicalWireDocument::parse(source).map_err(|error| error.to_string())?;
        let encoded = document.encode().map_err(|error| error.to_string())?;
        if encoded != source {
            return Err("canonical evidence changed bytes during validation".to_owned());
        }
        let projection = document
            .qualification_projection()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            document,
            encoded,
            projection,
        })
    }

    pub fn canonical_payload_digest(
        report: &AutomatedEvidenceReport,
        subject: &AutomatedRunSubject,
    ) -> Result<EvidenceDigest, String> {
        CanonicalWireDocument::payload_digest(report, subject).map_err(|error| error.to_string())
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
    pub fn target(&self) -> ExecutionTarget {
        self.projection.subject.target
    }

    #[must_use]
    pub fn repository_revision(&self) -> &str {
        &self.projection.subject.repository_revision
    }

    #[must_use]
    pub fn run(&self) -> AutomatedEvidenceRunView<'_> {
        AutomatedEvidenceRunView {
            run: &self.projection.run,
        }
    }

    #[must_use]
    pub fn provenance(&self) -> &RunProvenance {
        &self.projection.run.provenance
    }

    #[must_use]
    pub fn payload_digest(&self) -> &EvidenceDigest {
        &self.projection.payload_digest
    }

    #[must_use]
    pub fn binding_digest(&self) -> &EvidenceDigest {
        &self.projection.binding_digest
    }

    #[must_use]
    pub fn catalog_digest(&self) -> &EvidenceDigest {
        &self.projection.subject.closed_catalog_digest
    }

    #[must_use]
    pub fn executable_digest(&self) -> &EvidenceDigest {
        &self.projection.subject.executable_digest
    }

    #[must_use]
    pub fn feature_corpus_digest(&self) -> &EvidenceDigest {
        &self.projection.subject.feature_corpus_digest
    }

    #[must_use]
    pub fn fixture_inventory_digest(&self) -> &EvidenceDigest {
        &self.projection.subject.fixture_inventory_digest
    }

    #[must_use]
    pub fn marker(&self) -> String {
        self.projection.marker()
    }

    #[must_use]
    pub fn is_success(&self) -> bool {
        self.projection.is_success()
    }

    #[must_use]
    pub(crate) fn qualification_view(&self) -> AutomatedEvidenceQualificationView<'_> {
        AutomatedEvidenceQualificationView {
            canonical_bytes: &self.encoded,
            evidence: &self.projection,
        }
    }

    pub(crate) fn published_authority(&self) -> Result<AutomatedRunAuthority, String> {
        let subject = AutomatedRunSubject::new(
            self.projection.subject.target,
            self.projection.subject.executable_digest.clone(),
            self.projection.subject.feature_corpus_digest.clone(),
            self.projection.subject.fixture_inventory_digest.clone(),
            self.projection.subject.repository_revision.clone(),
        );
        if subject.digest() != self.projection.subject.subject_digest {
            return Err("canonical document subject digest is not reproducible".to_owned());
        }
        let run = RunIdentity::new(
            self.projection.run.invocation_id.clone(),
            self.projection.run.payload_digest.clone(),
            self.projection.run.executor.clone(),
            self.projection.run.environment.clone(),
            self.projection.run.provenance.clone(),
        )
        .map_err(|error| format!("reconstruct published acceptance run identity: {error}"))?;
        if !self.run().matches_identity(&run) {
            return Err("canonical document run identity is not reproducible".to_owned());
        }
        Ok(AutomatedRunAuthority::new(subject, run))
    }

    #[cfg(test)]
    pub(crate) fn forge_requirement_for_qualification_test(
        &self,
        requirement_id: acacia_validation::RequirementId,
    ) -> Result<(Self, AutomatedRunAuthority), String> {
        let subject = AutomatedRunSubject::new(
            self.projection.subject.target,
            self.projection.subject.executable_digest.clone(),
            self.projection.subject.feature_corpus_digest.clone(),
            self.projection.subject.fixture_inventory_digest.clone(),
            self.projection.subject.repository_revision.clone(),
        );
        let original_run = self.projection.run.clone();
        let (document, run) = self
            .document
            .forge_requirement_for_qualification_test(requirement_id, |payload_digest| {
                let log_digest = acacia_validation::NamedDigest::new(
                    "acceptance-report",
                    payload_digest.clone(),
                )
                .map_err(|error| error.to_string())?;
                let provenance = RunProvenance::new(acacia_validation::RunProvenanceInput {
                    repository: original_run.provenance.repository().clone(),
                    catalog_digest: original_run.provenance.catalog_digest().clone(),
                    host_triple: original_run.provenance.host_triple().to_owned(),
                    tool_versions: original_run.provenance.tool_versions().to_vec(),
                    features: original_run.provenance.features().to_vec(),
                    seed: original_run.provenance.seed(),
                    fixture_digests: original_run.provenance.fixture_digests().to_vec(),
                    log_digests: vec![log_digest],
                })
                .map_err(|error| error.to_string())?;
                RunIdentity::new(
                    original_run.invocation_id.clone(),
                    payload_digest.clone(),
                    original_run.executor.clone(),
                    original_run.environment.clone(),
                    provenance,
                )
                .map_err(|error| error.to_string())
            })
            .map_err(|error| error.to_string())?;
        let encoded = document.encode().map_err(|error| error.to_string())?;
        let projection = document
            .qualification_projection()
            .map_err(|error| error.to_string())?;
        let authority = AutomatedRunAuthority::new(subject, run);
        Ok((
            Self {
                document,
                encoded,
                projection,
            },
            authority,
        ))
    }
}
