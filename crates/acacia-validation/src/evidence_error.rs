use std::fmt;

use crate::{EvidenceDigest, MutationId, NegativeControlId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObservationKind {
    Primary,
    NegativeControl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceIssue {
    MissingRunField {
        field: &'static str,
    },
    DuplicateRunProvenanceEntry {
        collection: &'static str,
        value: String,
    },
    InvalidDigest {
        component: &'static str,
        mapping_index: Option<usize>,
        observation: Option<ObservationKind>,
    },
    RunIdentityDigestMismatch,
    MappingRunMismatch {
        mapping_index: usize,
    },
    MappingEnvironmentMismatch {
        mapping_index: usize,
    },
    MissingMappingField {
        mapping_index: usize,
        field: &'static str,
    },
    EvidenceIdDigestMismatch {
        mapping_index: usize,
    },
    ObservationBindingMismatch {
        mapping_index: usize,
        observation: ObservationKind,
        field: &'static str,
    },
    ObservationDigestMismatch {
        mapping_index: usize,
        observation: ObservationKind,
    },
    MissingArtifactField {
        mapping_index: usize,
        observation: ObservationKind,
        field: &'static str,
    },
    ArtifactLengthMismatch {
        mapping_index: usize,
        observation: ObservationKind,
        declared: usize,
        actual: usize,
    },
    ArtifactDigestMismatch {
        mapping_index: usize,
        observation: ObservationKind,
    },
    MissingTargetScope {
        mapping_index: usize,
        observation: ObservationKind,
    },
    ZeroExpectedTargetCount {
        mapping_index: usize,
        observation: ObservationKind,
    },
    ObservedTargetCountMismatch {
        mapping_index: usize,
        observation: ObservationKind,
        declared: usize,
        actual: usize,
    },
    MissingObservedTarget {
        mapping_index: usize,
        observation: ObservationKind,
        target_index: usize,
    },
    DuplicateObservedTarget {
        mapping_index: usize,
        observation: ObservationKind,
        target: String,
    },
    IncompletePassingTargets {
        mapping_index: usize,
        observation: ObservationKind,
        expected: usize,
        observed: usize,
    },
    NoncanonicalNegativeControlOrder {
        mapping_index: usize,
    },
    DuplicateNegativeControlId {
        mapping_index: usize,
        control_id: NegativeControlId,
    },
    DuplicateMutationId {
        mapping_index: usize,
        mutation_id: MutationId,
    },
    NegativeControlBindingMismatch {
        mapping_index: usize,
        field: &'static str,
    },
    NegativeControlTargetMismatch {
        mapping_index: usize,
    },
    InvalidMutationEvidence {
        mapping_index: usize,
    },
    MutationSourceMismatch {
        mapping_index: usize,
    },
    MutationOracleInputMismatch {
        mapping_index: usize,
    },
    MutationOutcomeMismatch {
        mapping_index: usize,
    },
    DuplicateEvidenceId {
        mapping_index: usize,
        evidence_id: EvidenceDigest,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceValidationError {
    pub(crate) issues: Vec<EvidenceIssue>,
}

impl EvidenceValidationError {
    pub fn issues(&self) -> &[EvidenceIssue] {
        &self.issues
    }
}

impl fmt::Display for EvidenceValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "evidence bundle contains {} issue(s)",
            self.issues.len()
        )
    }
}

impl std::error::Error for EvidenceValidationError {}

pub(crate) fn finish_validation(issues: Vec<EvidenceIssue>) -> Result<(), EvidenceValidationError> {
    if issues.is_empty() {
        Ok(())
    } else {
        Err(EvidenceValidationError { issues })
    }
}
