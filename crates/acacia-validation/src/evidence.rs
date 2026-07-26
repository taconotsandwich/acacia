use std::{
    collections::BTreeSet,
    fmt::{self, Write as _},
};

use sha2::{Digest, Sha256};

use crate::{
    evidence_error::{finish_validation, EvidenceIssue, EvidenceValidationError, ObservationKind},
    evidence_validation::{
        digest_is_well_formed, validate_bundle, validate_digest, validate_single_mapping,
    },
    RequirementId, ValidationOutcome,
};

const DIGEST_PREFIX: &str = "sha256:";
const SHA256_HEX_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EvidenceDigest(pub(crate) String);

impl EvidenceDigest {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let digest = Sha256::digest(bytes);
        format_digest(digest.as_slice())
    }

    pub fn parse(value: impl Into<String>) -> Result<Self, EvidenceValidationError> {
        let digest = Self(value.into());
        let mut issues = Vec::new();
        validate_digest(&digest, "digest", None, None, &mut issues);
        finish_validation(issues).map(|()| digest)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EvidenceDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunIdentity {
    pub(crate) id: EvidenceDigest,
    pub(crate) invocation_id: String,
    pub(crate) subject_digest: EvidenceDigest,
    pub(crate) executor: String,
    pub(crate) environment: String,
}

impl RunIdentity {
    pub fn new(
        invocation_id: impl Into<String>,
        subject_digest: EvidenceDigest,
        executor: impl Into<String>,
        environment: impl Into<String>,
    ) -> Result<Self, EvidenceValidationError> {
        let mut run = Self {
            id: EvidenceDigest(String::new()),
            invocation_id: invocation_id.into(),
            subject_digest,
            executor: executor.into(),
            environment: environment.into(),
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

    pub(crate) fn expected_id(&self) -> EvidenceDigest {
        canonical_digest(
            "acacia-validation-run",
            [
                self.invocation_id.as_bytes(),
                self.subject_digest.as_str().as_bytes(),
                self.executor.as_bytes(),
                self.environment.as_bytes(),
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
        validate_digest(&self.id, "run", None, None, issues);
        if digest_is_well_formed(&self.id) && self.id != self.expected_id() {
            issues.push(EvidenceIssue::RunIdentityDigestMismatch);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetCardinality {
    pub(crate) scope: String,
    pub(crate) expected_count: usize,
    pub(crate) observed_count: usize,
    pub(crate) observed_targets: Vec<String>,
}

impl TargetCardinality {
    pub fn new(
        scope: impl Into<String>,
        expected_count: usize,
        observed_targets: Vec<String>,
    ) -> Result<Self, EvidenceValidationError> {
        let targets = Self {
            scope: scope.into(),
            expected_count,
            observed_count: observed_targets.len(),
            observed_targets,
        };
        let mut issues = Vec::new();
        targets.validate_into(0, ObservationKind::Primary, &mut issues);
        finish_validation(issues).map(|()| targets)
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn expected_count(&self) -> usize {
        self.expected_count
    }

    pub fn observed_count(&self) -> usize {
        self.observed_count
    }

    pub fn observed_targets(&self) -> &[String] {
        &self.observed_targets
    }

    pub(crate) fn validate_into(
        &self,
        mapping_index: usize,
        observation: ObservationKind,
        issues: &mut Vec<EvidenceIssue>,
    ) {
        if self.scope.trim().is_empty() {
            issues.push(EvidenceIssue::MissingTargetScope {
                mapping_index,
                observation,
            });
        }
        if self.expected_count == 0 {
            issues.push(EvidenceIssue::ZeroExpectedTargetCount {
                mapping_index,
                observation,
            });
        }
        if self.observed_count != self.observed_targets.len() {
            issues.push(EvidenceIssue::ObservedTargetCountMismatch {
                mapping_index,
                observation,
                declared: self.observed_count,
                actual: self.observed_targets.len(),
            });
        }
        let mut seen = BTreeSet::new();
        for (target_index, target) in self.observed_targets.iter().enumerate() {
            if target.trim().is_empty() {
                issues.push(EvidenceIssue::MissingObservedTarget {
                    mapping_index,
                    observation,
                    target_index,
                });
            } else if !seen.insert(target) {
                issues.push(EvidenceIssue::DuplicateObservedTarget {
                    mapping_index,
                    observation,
                    target: target.clone(),
                });
            }
        }
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.expected_count == self.observed_count
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ObservationVerdict {
    Validation(ValidationOutcome),
    NegativeControl {
        id: String,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EvidenceObservation {
    pub(crate) digest: EvidenceDigest,
    pub(crate) run_id: EvidenceDigest,
    pub(crate) requirement_id: RequirementId,
    pub(crate) oracle_id: String,
    pub(crate) verdict: ObservationVerdict,
    pub(crate) artifact: EvidenceArtifact,
    pub(crate) targets: TargetCardinality,
}

impl EvidenceObservation {
    fn new(
        run_id: EvidenceDigest,
        requirement_id: RequirementId,
        oracle_id: String,
        verdict: ObservationVerdict,
        artifact: EvidenceArtifact,
        targets: TargetCardinality,
    ) -> Self {
        let mut observation = Self {
            digest: EvidenceDigest(String::new()),
            run_id,
            requirement_id,
            oracle_id,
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
            self.requirement_id.as_str().as_bytes(),
            self.oracle_id.as_bytes(),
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NegativeControlEvidence {
    pub(crate) id: String,
    pub(crate) outcome: NegativeControlOutcome,
    pub(crate) evidence_id: EvidenceDigest,
    pub(crate) run_id: EvidenceDigest,
    pub(crate) requirement_id: RequirementId,
    pub(crate) oracle_id: String,
    pub(crate) observation: EvidenceObservation,
}

impl NegativeControlEvidence {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn outcome(&self) -> NegativeControlOutcome {
        self.outcome
    }

    pub fn observation_digest(&self) -> &EvidenceDigest {
        &self.observation.digest
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceMapping {
    pub(crate) evidence_id: EvidenceDigest,
    pub(crate) run_id: EvidenceDigest,
    pub(crate) requirement_id: RequirementId,
    pub(crate) oracle_id: String,
    pub(crate) outcome: ValidationOutcome,
    pub(crate) observation: EvidenceObservation,
    pub(crate) negative_control: Option<NegativeControlEvidence>,
}

impl EvidenceMapping {
    pub fn new(
        run: &RunIdentity,
        requirement_id: RequirementId,
        oracle_id: impl Into<String>,
        outcome: ValidationOutcome,
        artifact: EvidenceArtifact,
        targets: TargetCardinality,
    ) -> Result<Self, EvidenceValidationError> {
        let oracle_id = oracle_id.into();
        let observation = EvidenceObservation::new(
            run.id.clone(),
            requirement_id.clone(),
            oracle_id.clone(),
            ObservationVerdict::Validation(outcome),
            artifact,
            targets,
        );
        let mut mapping = Self {
            evidence_id: EvidenceDigest(String::new()),
            run_id: run.id.clone(),
            requirement_id,
            oracle_id,
            outcome,
            observation,
            negative_control: None,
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
        control_id: impl Into<String>,
        outcome: NegativeControlOutcome,
        artifact: EvidenceArtifact,
        targets: TargetCardinality,
    ) -> Result<Self, EvidenceValidationError> {
        let control_id = control_id.into();
        let observation = EvidenceObservation::new(
            self.run_id.clone(),
            self.requirement_id.clone(),
            self.oracle_id.clone(),
            ObservationVerdict::NegativeControl {
                id: control_id.clone(),
                outcome,
            },
            artifact,
            targets,
        );
        self.negative_control = Some(NegativeControlEvidence {
            id: control_id,
            outcome,
            evidence_id: self.evidence_id.clone(),
            run_id: self.run_id.clone(),
            requirement_id: self.requirement_id.clone(),
            oracle_id: self.oracle_id.clone(),
            observation,
        });
        validate_single_mapping(&self).map(|()| self)
    }

    pub fn evidence_id(&self) -> &EvidenceDigest {
        &self.evidence_id
    }

    pub fn run_id(&self) -> &EvidenceDigest {
        &self.run_id
    }

    pub fn requirement_id(&self) -> &RequirementId {
        &self.requirement_id
    }

    pub fn oracle_id(&self) -> &str {
        &self.oracle_id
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

    pub fn negative_control(&self) -> Option<&NegativeControlEvidence> {
        self.negative_control.as_ref()
    }

    pub(crate) fn expected_evidence_id(&self) -> EvidenceDigest {
        canonical_digest(
            "acacia-validation-evidence",
            [
                self.run_id.as_str().as_bytes(),
                self.requirement_id.as_str().as_bytes(),
                self.oracle_id.as_bytes(),
                self.outcome.as_str().as_bytes(),
                self.observation.digest.as_str().as_bytes(),
            ],
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceBundle {
    pub(crate) run: RunIdentity,
    pub(crate) mappings: Vec<EvidenceMapping>,
}

impl EvidenceBundle {
    pub fn new(
        run: RunIdentity,
        mappings: Vec<EvidenceMapping>,
    ) -> Result<Self, EvidenceValidationError> {
        let bundle = Self { run, mappings };
        bundle.validate().map(|()| bundle)
    }

    pub fn run(&self) -> &RunIdentity {
        &self.run
    }

    pub fn mappings(&self) -> &[EvidenceMapping] {
        &self.mappings
    }

    pub fn validate(&self) -> Result<(), EvidenceValidationError> {
        validate_bundle(self)
    }
}
pub(crate) fn digest_is_well_formed_local(digest: &EvidenceDigest) -> bool {
    digest.0.strip_prefix(DIGEST_PREFIX).is_some_and(|hex| {
        hex.len() == SHA256_HEX_LEN
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

pub(crate) fn canonical_digest<'a>(
    domain: &str,
    fields: impl IntoIterator<Item = &'a [u8]>,
) -> EvidenceDigest {
    let mut hasher = Sha256::new();
    update_length_prefixed(&mut hasher, domain.as_bytes());
    for field in fields {
        update_length_prefixed(&mut hasher, field);
    }
    let digest = hasher.finalize();
    format_digest(digest.as_slice())
}

fn update_length_prefixed(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}

fn format_digest(bytes: &[u8]) -> EvidenceDigest {
    let mut value = String::with_capacity(DIGEST_PREFIX.len() + bytes.len() * 2);
    value.push_str(DIGEST_PREFIX);
    for byte in bytes {
        write!(&mut value, "{byte:02x}").expect("writing to a string cannot fail");
    }
    EvidenceDigest(value)
}
