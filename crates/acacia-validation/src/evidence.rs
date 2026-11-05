use serde::{Deserialize, Serialize};

use crate::{
    EvidenceBundle, EvidenceDefinitionId, EvidenceDigest, MutationEvidence, MutationOutcome,
    NegativeControlId, OracleId, RequirementId, RunProvenance, TargetCardinality,
    ValidationOutcome,
    evidence_digest::canonical_digest,
    evidence_error::{EvidenceIssue, EvidenceValidationError, ObservationKind, finish_validation},
    evidence_validation::{digest_is_well_formed, validate_digest},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunIdentity {
    pub(crate) id: EvidenceDigest,
    pub(crate) invocation_id: String,
    pub(crate) subject_digest: EvidenceDigest,
    pub(crate) executor: String,
    pub(crate) environment: String,
    pub(crate) provenance: RunProvenance,
}

impl RunIdentity {
    pub fn new(
        invocation_id: impl Into<String>,
        subject_digest: EvidenceDigest,
        executor: impl Into<String>,
        environment: impl Into<String>,
        provenance: RunProvenance,
    ) -> Result<Self, EvidenceValidationError> {
        let mut run = Self {
            id: EvidenceDigest(String::new()),
            invocation_id: invocation_id.into(),
            subject_digest,
            executor: executor.into(),
            environment: environment.into(),
            provenance,
        };
        run.id = run.expected_id();
        let mut issues = Vec::new();
        run.validate_into(&mut issues);
        finish_validation(issues).map(|()| run)
    }

    pub fn id(&self) -> &EvidenceDigest {
        &self.id
    }

    pub fn invocation_id(&self) -> &str {
        &self.invocation_id
    }

    pub fn subject_digest(&self) -> &EvidenceDigest {
        &self.subject_digest
    }

    pub fn executor(&self) -> &str {
        &self.executor
    }

    pub fn environment(&self) -> &str {
        &self.environment
    }

    pub fn provenance(&self) -> &RunProvenance {
        &self.provenance
    }

    pub(crate) fn expected_id(&self) -> EvidenceDigest {
        let provenance_digest = self.provenance.digest();
        canonical_digest(
            "acacia-validation-run",
            [
                self.invocation_id.as_bytes(),
                self.subject_digest.as_str().as_bytes(),
                self.executor.as_bytes(),
                self.environment.as_bytes(),
                provenance_digest.as_str().as_bytes(),
            ],
        )
    }

    pub(crate) fn validate_into(&self, issues: &mut Vec<EvidenceIssue>) {
        for (field, value) in [
            ("invocation_id", self.invocation_id.as_str()),
            ("executor", self.executor.as_str()),
            ("environment", self.environment.as_str()),
        ] {
            if value.trim().is_empty() {
                issues.push(EvidenceIssue::MissingRunField { field });
            }
        }
        validate_digest(&self.subject_digest, "subject", None, None, issues);
        self.provenance.validate_into(issues);
        validate_digest(&self.id, "run", None, None, issues);
        if digest_is_well_formed(&self.id) && self.id != self.expected_id() {
            issues.push(EvidenceIssue::RunIdentityDigestMismatch);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceArtifact {
    pub(crate) locator: String,
    pub(crate) media_type: String,
    pub(crate) content: Vec<u8>,
    pub(crate) byte_len: usize,
    pub(crate) digest: EvidenceDigest,
}

impl EvidenceArtifact {
    pub fn new(
        locator: impl Into<String>,
        media_type: impl Into<String>,
        content: impl Into<Vec<u8>>,
    ) -> Result<Self, EvidenceValidationError> {
        let content = content.into();
        let artifact = Self {
            locator: locator.into(),
            media_type: media_type.into(),
            byte_len: content.len(),
            digest: EvidenceDigest::from_bytes(&content),
            content,
        };
        let mut issues = Vec::new();
        artifact.validate_into(0, ObservationKind::Primary, &mut issues);
        finish_validation(issues).map(|()| artifact)
    }

    pub fn locator(&self) -> &str {
        &self.locator
    }

    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    pub fn content(&self) -> &[u8] {
        &self.content
    }

    pub fn byte_len(&self) -> usize {
        self.byte_len
    }

    pub fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }

    pub(crate) fn validate_into(
        &self,
        mapping_index: usize,
        observation: ObservationKind,
        issues: &mut Vec<EvidenceIssue>,
    ) {
        for (field, value) in [
            ("locator", self.locator.as_str()),
            ("media_type", self.media_type.as_str()),
        ] {
            if value.trim().is_empty() {
                issues.push(EvidenceIssue::MissingArtifactField {
                    mapping_index,
                    observation,
                    field,
                });
            }
        }
        validate_digest(
            &self.digest,
            "artifact",
            Some(mapping_index),
            Some(observation),
            issues,
        );
        if self.byte_len != self.content.len() {
            issues.push(EvidenceIssue::ArtifactLengthMismatch {
                mapping_index,
                observation,
                declared: self.byte_len,
                actual: self.content.len(),
            });
        }
        if digest_is_well_formed(&self.digest)
            && self.digest != EvidenceDigest::from_bytes(&self.content)
        {
            issues.push(EvidenceIssue::ArtifactDigestMismatch {
                mapping_index,
                observation,
            });
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NegativeControlOutcome {
    Detected,
    Missed,
    NotRun,
}

impl NegativeControlOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Detected => "detected",
            Self::Missed => "missed",
            Self::NotRun => "not-run",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceSubject {
    definition_id: EvidenceDefinitionId,
    requirement_id: RequirementId,
    oracle_id: OracleId,
    environment: String,
}

impl EvidenceSubject {
    pub fn new(
        definition_id: EvidenceDefinitionId,
        requirement_id: RequirementId,
        oracle_id: OracleId,
        environment: impl Into<String>,
    ) -> Result<Self, EvidenceValidationError> {
        let subject = Self {
            definition_id,
            requirement_id,
            oracle_id,
            environment: environment.into(),
        };
        let mut issues = Vec::new();
        if subject.environment.trim().is_empty() {
            issues.push(EvidenceIssue::MissingMappingField {
                mapping_index: 0,
                field: "environment",
            });
        }
        finish_validation(issues).map(|()| subject)
    }

    pub fn definition_id(&self) -> &EvidenceDefinitionId {
        &self.definition_id
    }

    pub fn requirement_id(&self) -> &RequirementId {
        &self.requirement_id
    }

    pub fn oracle_id(&self) -> &OracleId {
        &self.oracle_id
    }

    pub fn environment(&self) -> &str {
        &self.environment
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[serde(deny_unknown_fields)]
pub(crate) enum ObservationVerdict {
    Validation(ValidationOutcome),
    NegativeControl {
        id: NegativeControlId,
        outcome: NegativeControlOutcome,
    },
}

impl ObservationVerdict {
    pub(crate) fn label(&self) -> String {
        match self {
            Self::Validation(outcome) => format!("validation:{}", outcome.as_str()),
            Self::NegativeControl { id, outcome } => {
                format!("negative-control:{id}:{}", outcome.as_str())
            }
        }
    }

    pub(crate) fn requires_complete_targets(&self) -> bool {
        matches!(
            self,
            Self::Validation(ValidationOutcome::Passed)
                | Self::NegativeControl {
                    outcome: NegativeControlOutcome::Detected,
                    ..
                }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EvidenceObservation {
    pub(crate) digest: EvidenceDigest,
    pub(crate) run_id: EvidenceDigest,
    pub(crate) definition_id: EvidenceDefinitionId,
    pub(crate) requirement_id: RequirementId,
    pub(crate) oracle_id: OracleId,
    pub(crate) environment: String,
    pub(crate) verdict: ObservationVerdict,
    pub(crate) artifact: EvidenceArtifact,
    pub(crate) targets: TargetCardinality,
}

impl EvidenceObservation {
    fn new(
        run_id: EvidenceDigest,
        subject: &EvidenceSubject,
        verdict: ObservationVerdict,
        artifact: EvidenceArtifact,
        targets: TargetCardinality,
    ) -> Self {
        let mut observation = Self {
            digest: EvidenceDigest(String::new()),
            run_id,
            definition_id: subject.definition_id.clone(),
            requirement_id: subject.requirement_id.clone(),
            oracle_id: subject.oracle_id.clone(),
            environment: subject.environment.clone(),
            verdict,
            artifact,
            targets,
        };
        observation.digest = observation.expected_digest();
        observation
    }

    pub(crate) fn expected_digest(&self) -> EvidenceDigest {
        let observed_count = self.targets.observed_count.to_string();
        let target_list_len = self.targets.observed_targets.len().to_string();
        let expected_count = self.targets.expected_count.to_string();
        let byte_len = self.artifact.byte_len.to_string();
        let verdict = self.verdict.label();
        let mut fields = vec![
            self.run_id.as_str().as_bytes(),
            self.definition_id.as_str().as_bytes(),
            self.requirement_id.as_str().as_bytes(),
            self.oracle_id.as_str().as_bytes(),
            self.environment.as_bytes(),
            verdict.as_bytes(),
            self.artifact.locator.as_bytes(),
            self.artifact.media_type.as_bytes(),
            self.artifact.digest.as_str().as_bytes(),
            byte_len.as_bytes(),
            self.targets.scope.as_bytes(),
            expected_count.as_bytes(),
            observed_count.as_bytes(),
            target_list_len.as_bytes(),
        ];
        fields.extend(
            self.targets
                .observed_targets
                .iter()
                .map(|target| target.as_bytes()),
        );
        canonical_digest("acacia-validation-observation", fields)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NegativeControlEvidence {
    pub(crate) id: NegativeControlId,
    pub(crate) outcome: NegativeControlOutcome,
    pub(crate) evidence_id: EvidenceDigest,
    pub(crate) run_id: EvidenceDigest,
    pub(crate) definition_id: EvidenceDefinitionId,
    pub(crate) requirement_id: RequirementId,
    pub(crate) oracle_id: OracleId,
    pub(crate) environment: String,
    pub(crate) mutation: MutationEvidence,
    pub(crate) observation: EvidenceObservation,
}

impl NegativeControlEvidence {
    pub fn id(&self) -> &NegativeControlId {
        &self.id
    }

    pub fn outcome(&self) -> NegativeControlOutcome {
        self.outcome
    }

    pub fn observation_digest(&self) -> &EvidenceDigest {
        &self.observation.digest
    }

    pub fn mutation_evidence(&self) -> &MutationEvidence {
        &self.mutation
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceMapping {
    pub(crate) evidence_id: EvidenceDigest,
    pub(crate) run_id: EvidenceDigest,
    pub(crate) definition_id: EvidenceDefinitionId,
    pub(crate) requirement_id: RequirementId,
    pub(crate) oracle_id: OracleId,
    pub(crate) environment: String,
    pub(crate) outcome: ValidationOutcome,
    pub(crate) observation: EvidenceObservation,
    pub(crate) negative_controls: Vec<NegativeControlEvidence>,
}

impl EvidenceMapping {
    pub fn new(
        run: &RunIdentity,
        subject: EvidenceSubject,
        outcome: ValidationOutcome,
        artifact: EvidenceArtifact,
        targets: TargetCardinality,
    ) -> Result<Self, EvidenceValidationError> {
        let observation = EvidenceObservation::new(
            run.id.clone(),
            &subject,
            ObservationVerdict::Validation(outcome),
            artifact,
            targets,
        );
        let mut mapping = Self {
            evidence_id: EvidenceDigest(String::new()),
            run_id: run.id.clone(),
            definition_id: subject.definition_id,
            requirement_id: subject.requirement_id,
            oracle_id: subject.oracle_id,
            environment: subject.environment,
            outcome,
            observation,
            negative_controls: Vec::new(),
        };
        mapping.evidence_id = mapping.expected_evidence_id();
        let bundle = EvidenceBundle {
            run: run.clone(),
            mappings: vec![mapping.clone()],
        };
        bundle.validate().map(|()| mapping)
    }

    pub fn with_negative_control(
        mut self,
        run: &RunIdentity,
        control_id: NegativeControlId,
        mutation: MutationEvidence,
        artifact: EvidenceArtifact,
        targets: TargetCardinality,
    ) -> Result<Self, EvidenceValidationError> {
        let outcome = match mutation.outcome() {
            MutationOutcome::Caught => NegativeControlOutcome::Detected,
            MutationOutcome::Survived => NegativeControlOutcome::Missed,
            MutationOutcome::Timeout | MutationOutcome::Unviable => NegativeControlOutcome::NotRun,
        };
        let observation = EvidenceObservation::new(
            self.run_id.clone(),
            &EvidenceSubject {
                definition_id: self.definition_id.clone(),
                requirement_id: self.requirement_id.clone(),
                oracle_id: self.oracle_id.clone(),
                environment: self.environment.clone(),
            },
            ObservationVerdict::NegativeControl {
                id: control_id.clone(),
                outcome,
            },
            artifact,
            targets,
        );
        self.negative_controls.push(NegativeControlEvidence {
            id: control_id,
            outcome,
            evidence_id: self.evidence_id.clone(),
            run_id: self.run_id.clone(),
            definition_id: self.definition_id.clone(),
            requirement_id: self.requirement_id.clone(),
            oracle_id: self.oracle_id.clone(),
            environment: self.environment.clone(),
            mutation,
            observation,
        });
        self.negative_controls
            .sort_by(|left, right| left.id.cmp(&right.id));
        let bundle = EvidenceBundle {
            run: run.clone(),
            mappings: vec![self.clone()],
        };
        bundle.validate().map(|()| self)
    }

    pub fn evidence_id(&self) -> &EvidenceDigest {
        &self.evidence_id
    }

    pub fn run_id(&self) -> &EvidenceDigest {
        &self.run_id
    }

    pub fn definition_id(&self) -> &EvidenceDefinitionId {
        &self.definition_id
    }

    pub fn requirement_id(&self) -> &RequirementId {
        &self.requirement_id
    }

    pub fn oracle_id(&self) -> &OracleId {
        &self.oracle_id
    }

    pub fn environment(&self) -> &str {
        &self.environment
    }

    pub fn outcome(&self) -> ValidationOutcome {
        self.outcome
    }

    pub fn artifact(&self) -> &EvidenceArtifact {
        &self.observation.artifact
    }

    pub fn targets(&self) -> &TargetCardinality {
        &self.observation.targets
    }

    pub fn observation_digest(&self) -> &EvidenceDigest {
        &self.observation.digest
    }

    pub fn negative_controls(&self) -> &[NegativeControlEvidence] {
        &self.negative_controls
    }

    pub(crate) fn canonicalize(&mut self) {
        self.negative_controls
            .sort_by(|left, right| left.id.cmp(&right.id));
    }

    pub(crate) fn expected_evidence_id(&self) -> EvidenceDigest {
        canonical_digest(
            "acacia-validation-evidence",
            [
                self.run_id.as_str().as_bytes(),
                self.definition_id.as_str().as_bytes(),
                self.requirement_id.as_str().as_bytes(),
                self.oracle_id.as_str().as_bytes(),
                self.environment.as_bytes(),
                self.outcome.as_str().as_bytes(),
                self.observation.digest.as_str().as_bytes(),
            ],
        )
    }
}
