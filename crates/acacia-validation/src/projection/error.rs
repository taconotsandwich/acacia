use crate::{ActionDisposition, CatalogValidationError, EvidenceDefinitionId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectionBindingKind {
    VerifierStep,
    Action,
}

impl ProjectionBindingKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::VerifierStep => "verifier step",
            Self::Action => "action",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectionBuildError {
    Catalog(CatalogValidationError),
    Serialization(String),
    InvalidBindingId {
        kind: ProjectionBindingKind,
        id: String,
    },
    DuplicateBindingId {
        kind: ProjectionBindingKind,
        id: String,
    },
    MissingEvidence {
        kind: ProjectionBindingKind,
        id: String,
    },
    DuplicateEvidenceReference {
        kind: ProjectionBindingKind,
        id: String,
        evidence_id: EvidenceDefinitionId,
    },
    UnknownEvidence {
        kind: ProjectionBindingKind,
        id: String,
        evidence_id: EvidenceDefinitionId,
    },
    ActionDispositionEvidenceMismatch {
        action_id: String,
        disposition: ActionDisposition,
    },
    CoveredActionEvidenceUnbound {
        action_id: String,
        evidence_id: EvidenceDefinitionId,
    },
    InvalidCommand {
        step_id: String,
        field: &'static str,
    },
    DuplicateCommand {
        first_step_id: String,
        duplicate_step_id: String,
    },
    InvalidInput {
        step_id: String,
        input_name: String,
    },
    DuplicateInput {
        step_id: String,
        input_name: String,
    },
    UnboundRequiredEvidence(EvidenceDefinitionId),
}

impl std::fmt::Display for ProjectionBuildError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Catalog(error) => error.fmt(formatter),
            Self::Serialization(message) => {
                write!(
                    formatter,
                    "could not fingerprint catalog projection: {message}"
                )
            }
            Self::InvalidBindingId { kind, id } => {
                write!(formatter, "invalid {} ID `{id}`", kind.as_str())
            }
            Self::DuplicateBindingId { kind, id } => {
                write!(formatter, "duplicate {} ID `{id}`", kind.as_str())
            }
            Self::MissingEvidence { kind, id } => {
                write!(formatter, "{} `{id}` has no evidence IDs", kind.as_str())
            }
            Self::DuplicateEvidenceReference {
                kind,
                id,
                evidence_id,
            } => write!(
                formatter,
                "{} `{id}` repeats evidence definition `{evidence_id}`",
                kind.as_str()
            ),
            Self::UnknownEvidence {
                kind,
                id,
                evidence_id,
            } => write!(
                formatter,
                "{} `{id}` references unknown evidence definition `{evidence_id}`",
                kind.as_str()
            ),
            Self::ActionDispositionEvidenceMismatch {
                action_id,
                disposition,
            } => write!(
                formatter,
                "action `{action_id}` with disposition {disposition:?} has incompatible evidence"
            ),
            Self::CoveredActionEvidenceUnbound {
                action_id,
                evidence_id,
            } => write!(
                formatter,
                "covered action `{action_id}` references evidence definition `{evidence_id}` without an executing verifier step"
            ),
            Self::InvalidCommand { step_id, field } => {
                write!(
                    formatter,
                    "verifier step `{step_id}` has invalid command {field}"
                )
            }
            Self::DuplicateCommand {
                first_step_id,
                duplicate_step_id,
            } => write!(
                formatter,
                "verifier steps `{first_step_id}` and `{duplicate_step_id}` define the same command and canonical inputs"
            ),
            Self::InvalidInput {
                step_id,
                input_name,
            } => write!(
                formatter,
                "verifier step `{step_id}` has invalid input `{input_name}`"
            ),
            Self::DuplicateInput {
                step_id,
                input_name,
            } => write!(
                formatter,
                "verifier step `{step_id}` repeats input `{input_name}`"
            ),
            Self::UnboundRequiredEvidence(id) => {
                write!(
                    formatter,
                    "required evidence definition `{id}` has no verifier step"
                )
            }
        }
    }
}

impl std::error::Error for ProjectionBuildError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectionCacheError {
    UnknownStep(String),
    Stale {
        step_id: String,
        recorded: String,
        expected: String,
    },
}

impl std::fmt::Display for ProjectionCacheError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownStep(step_id) => {
                write!(
                    formatter,
                    "cache record names unknown verifier step `{step_id}`"
                )
            }
            Self::Stale { step_id, .. } => {
                write!(
                    formatter,
                    "cache record for verifier step `{step_id}` is stale"
                )
            }
        }
    }
}

impl std::error::Error for ProjectionCacheError {}
