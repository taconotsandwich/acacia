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

#[derive(Debug, thiserror::Error)]
pub enum ProjectionBuildError {
    #[error("{0}")]
    Catalog(#[source] CatalogValidationError),
    #[error("could not fingerprint catalog projection: {0}")]
    Serialization(#[source] serde_json::Error),
    #[error("invalid {} ID `{id}`", .kind.as_str())]
    InvalidBindingId { kind: ProjectionBindingKind, id: String },
    #[error("duplicate {} ID `{id}`", .kind.as_str())]
    DuplicateBindingId { kind: ProjectionBindingKind, id: String },
    #[error("{} `{id}` has no evidence IDs", .kind.as_str())]
    MissingEvidence { kind: ProjectionBindingKind, id: String },
    #[error("{} `{id}` repeats evidence definition `{evidence_id}`", .kind.as_str())]
    DuplicateEvidenceReference {
        kind: ProjectionBindingKind,
        id: String,
        evidence_id: EvidenceDefinitionId,
    },
    #[error("{} `{id}` references unknown evidence definition `{evidence_id}`", .kind.as_str())]
    UnknownEvidence {
        kind: ProjectionBindingKind,
        id: String,
        evidence_id: EvidenceDefinitionId,
    },
    #[error("action `{action_id}` with disposition {disposition:?} has incompatible evidence")]
    ActionDispositionEvidenceMismatch {
        action_id: String,
        disposition: ActionDisposition,
    },
    #[error(
        "covered action `{action_id}` references evidence definition `{evidence_id}` without an executing verifier step"
    )]
    CoveredActionEvidenceUnbound {
        action_id: String,
        evidence_id: EvidenceDefinitionId,
    },
    #[error("verifier step `{step_id}` has invalid command {field}")]
    InvalidCommand { step_id: String, field: &'static str },
    #[error("verifier steps `{first_step_id}` and `{duplicate_step_id}` define the same command and canonical inputs")]
    DuplicateCommand {
        first_step_id: String,
        duplicate_step_id: String,
    },
    #[error("verifier step `{step_id}` has invalid input `{input_name}`")]
    InvalidInput { step_id: String, input_name: String },
    #[error("verifier step `{step_id}` repeats input `{input_name}`")]
    DuplicateInput { step_id: String, input_name: String },
    #[error("required evidence definition `{0}` has no verifier step")]
    UnboundRequiredEvidence(EvidenceDefinitionId),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectionCacheError {
    #[error("cache record names unknown verifier step `{0}`")]
    UnknownStep(String),
    #[error("cache record for verifier step `{step_id}` is stale")]
    Stale {
        step_id: String,
        recorded: String,
        expected: String,
    },
}
