use std::fmt;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAnalyzeRequest, ImportTarget, ImporterRequest,
};
use acacia_core::AssetId;
use acacia_process_supervisor::{ProcessRunError, ProcessRunErrorKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportFailurePhase {
    Preparation,
    Analysis,
    Evaluation,
    Execution,
    Publication,
}

impl ImportFailurePhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Preparation => "preparation",
            Self::Analysis => "analysis",
            Self::Evaluation => "evaluation",
            Self::Execution => "execution",
            Self::Publication => "publication",
        }
    }
}

impl fmt::Display for ImportFailurePhase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportFailureKind {
    Io,
    SourceNotFound,
    InvalidInput,
    ImporterUnavailable,
    ImporterRejected,
    InvalidAction,
    InvalidOutput,
    InputsChanged,
    StoreRejected,
    TimedOut,
    Canceled,
}

impl ImportFailureKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Io => "io",
            Self::SourceNotFound => "source_not_found",
            Self::InvalidInput => "invalid_input",
            Self::ImporterUnavailable => "importer_unavailable",
            Self::ImporterRejected => "importer_rejected",
            Self::InvalidAction => "invalid_action",
            Self::InvalidOutput => "invalid_output",
            Self::InputsChanged => "inputs_changed",
            Self::StoreRejected => "store_rejected",
            Self::TimedOut => "timed_out",
            Self::Canceled => "canceled",
        }
    }
}

impl fmt::Display for ImportFailureKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum ImportFailureContext {
    Project {
        project_root: String,
    },
    Importer {
        importer_id: String,
    },
    Source {
        source_path: String,
        source_key: Option<AssetKey>,
        asset_id: Option<AssetId>,
        importer_id: Option<String>,
    },
    Action {
        source_path: String,
        // Boxed: an inline identity makes this variant an order of magnitude
        // larger than the rest, and the whole failure travels inside the
        // worker frames.
        action: Box<ImportActionIdentity>,
    },
}

impl ImportFailureContext {
    fn label(&self) -> &str {
        match self {
            Self::Project { project_root } => project_root,
            Self::Importer { importer_id } => importer_id,
            Self::Source { source_path, .. } | Self::Action { source_path, .. } => source_path,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, thiserror::Error)]
#[error("import {phase} failed for '{}': {message}", .context.label())]
#[serde(try_from = "ImportFailureFields", into = "ImportFailureFields")]
pub struct ImportFailure {
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    target: ImportTarget,
    // Boxed: failures travel as the `Err` half of most import results, so the
    // context stays behind a pointer to keep those results small.
    context: Box<ImportFailureContext>,
    message: String,
    /// The source field the importer refused, by its path in the source
    /// document.
    field: Option<Box<str>>,
    process: Option<Box<ProcessRunError>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportFailureFields {
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    target: ImportTarget,
    context: ImportFailureContext,
    message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    process: Option<Box<ProcessRunError>>,
}

impl ImportFailure {
    pub fn new(
        phase: ImportFailurePhase,
        kind: ImportFailureKind,
        target: ImportTarget,
        context: ImportFailureContext,
        message: impl Into<String>,
    ) -> Result<Self, ImportFailureContractError> {
        let message = message.into();
        if message.trim().is_empty() {
            return Err(ImportFailureContractError::EmptyMessage);
        }
        validate_context(&context)?;
        if let ImportFailureContext::Action { action, .. } = &context
            && action.target() != &target
        {
            return Err(ImportFailureContractError::ActionTargetMismatch);
        }
        Ok(Self {
            phase,
            kind,
            target,
            context: Box::new(context),
            message,
            field: None,
            process: None,
        })
    }

    pub const fn phase(&self) -> ImportFailurePhase {
        self.phase
    }

    pub const fn kind(&self) -> ImportFailureKind {
        self.kind
    }

    pub const fn target(&self) -> &ImportTarget {
        &self.target
    }

    pub fn context(&self) -> &ImportFailureContext {
        &self.context
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// The failure, about the source field at `field`.
    pub fn with_field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into().into_boxed_str());
        self
    }

    /// The source field the importer refused, when it named one.
    pub fn field(&self) -> Option<&str> {
        self.field.as_deref()
    }

    pub fn with_process(mut self, error: ProcessRunError) -> Self {
        self.kind = process_failure_kind(error.kind);
        self.process = Some(Box::new(error));
        self
    }

    pub fn process(&self) -> Option<&ProcessRunError> {
        self.process.as_deref()
    }

    pub fn into_process(mut self) -> Result<ProcessRunError, Self> {
        match self.process.take() {
            Some(error) => Ok(*error),
            None => Err(self),
        }
    }
}

fn process_failure_kind(kind: ProcessRunErrorKind) -> ImportFailureKind {
    match kind {
        ProcessRunErrorKind::Canceled => ImportFailureKind::Canceled,
        ProcessRunErrorKind::Deadline => ImportFailureKind::TimedOut,
        _ => ImportFailureKind::ImporterUnavailable,
    }
}

impl TryFrom<ImportFailureFields> for ImportFailure {
    type Error = ImportFailureContractError;

    fn try_from(fields: ImportFailureFields) -> Result<Self, Self::Error> {
        let mut failure = Self::new(
            fields.phase,
            fields.kind,
            fields.target,
            fields.context,
            fields.message,
        )?;
        if let Some(field) = fields.field {
            failure = failure.with_field(field);
        }
        match fields.process {
            Some(error) if failure.kind == process_failure_kind(error.kind) => {
                Ok(failure.with_process(*error))
            }
            Some(_) => Err(ImportFailureContractError::ProcessKindMismatch),
            None => Ok(failure),
        }
    }
}

impl From<ImportFailure> for ImportFailureFields {
    fn from(failure: ImportFailure) -> Self {
        Self {
            phase: failure.phase,
            kind: failure.kind,
            target: failure.target,
            context: *failure.context,
            message: failure.message,
            field: failure.field.map(String::from),
            process: failure.process,
        }
    }
}

impl PartialEq for ImportFailure {
    fn eq(&self, other: &Self) -> bool {
        self.phase == other.phase
            && self.kind == other.kind
            && self.target == other.target
            && self.context == other.context
            && self.message == other.message
            && self.field == other.field
            && self.process == other.process
    }
}

impl Eq for ImportFailure {}

pub fn validate_failure_match(
    importer_id: &str,
    request: &ImporterRequest,
    target: &ImportTarget,
    failure: &ImportFailure,
) -> Result<(), ImportFailureMatchError> {
    if failure.target() != target {
        return Err(ImportFailureMatchError::Target);
    }
    let expected_phase = match request {
        ImporterRequest::ValidateSettings(_) | ImporterRequest::Analyze(_) => {
            ImportFailurePhase::Analysis
        }
        ImporterRequest::Execute(_) => ImportFailurePhase::Execution,
    };
    if failure.phase() != expected_phase {
        return Err(ImportFailureMatchError::Phase {
            expected: expected_phase,
            actual: failure.phase(),
        });
    }
    let matches = match (request, failure.context()) {
        (
            ImporterRequest::ValidateSettings(_),
            ImportFailureContext::Importer {
                importer_id: failed_importer_id,
            },
        ) => failed_importer_id == importer_id,
        (ImporterRequest::Analyze(request), ImportFailureContext::Source { .. }) => {
            source_context_matches(importer_id, request, failure.context())
        }
        (
            ImporterRequest::Execute(request),
            ImportFailureContext::Action {
                source_path,
                action,
            },
        ) => {
            request.importer().importer_id() == importer_id
                && source_path == request.source_path()
                && action.as_ref() == request.identity()
        }
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(ImportFailureMatchError::Context)
    }
}

fn source_context_matches(
    importer_id: &str,
    request: &ImportAnalyzeRequest,
    context: &ImportFailureContext,
) -> bool {
    matches!(
        context,
        ImportFailureContext::Source {
            source_path,
            source_key: Some(source_key),
            asset_id: Some(asset_id),
            importer_id: Some(failed_importer_id),
        } if source_path == request.source_path()
            && source_key == request.source_key()
            && *asset_id == request.asset_id()
            && failed_importer_id == importer_id
    )
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ImportFailureMatchError {
    #[error("import worker failure target does not match the active worker target")]
    Target,
    #[error("import worker failure phase `{actual}` does not match `{expected}`")]
    Phase {
        expected: ImportFailurePhase,
        actual: ImportFailurePhase,
    },
    #[error("import worker failure context does not match the active request")]
    Context,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ImportFailureContractError {
    #[error("import failure kind does not match its process failure")]
    ProcessKindMismatch,
    #[error("import failure message must not be empty")]
    EmptyMessage,
    #[error("import failure project root must not be empty or contain control characters")]
    InvalidProjectRoot,
    #[error("import failure source path must not be empty or contain control characters")]
    InvalidSourcePath,
    #[error("import failure importer id is not canonical")]
    InvalidImporterId,
    #[error("import failure source key must be a fragmentless project asset key")]
    InvalidSourceKey,
    #[error("import failure target does not match its action target")]
    ActionTargetMismatch,
}

fn validate_context(context: &ImportFailureContext) -> Result<(), ImportFailureContractError> {
    match context {
        ImportFailureContext::Project { project_root } => {
            validate_path(project_root, ImportFailureContractError::InvalidProjectRoot)
        }
        ImportFailureContext::Importer { importer_id } => validate_importer_id(importer_id),
        ImportFailureContext::Source {
            source_path,
            source_key,
            importer_id,
            ..
        } => {
            validate_path(source_path, ImportFailureContractError::InvalidSourcePath)?;
            if let Some(source_key) = source_key
                && (source_key.scheme() != "project" || source_key.fragment().is_some())
            {
                return Err(ImportFailureContractError::InvalidSourceKey);
            }
            if let Some(importer_id) = importer_id {
                validate_importer_id(importer_id)?;
            }
            Ok(())
        }
        ImportFailureContext::Action {
            source_path,
            action,
        } => {
            validate_path(source_path, ImportFailureContractError::InvalidSourcePath)?;
            if action.primary().source_key().scheme() != "project"
                || action.primary().source_key().fragment().is_some()
            {
                return Err(ImportFailureContractError::InvalidSourceKey);
            }
            Ok(())
        }
    }
}

fn validate_path(
    path: &str,
    error: ImportFailureContractError,
) -> Result<(), ImportFailureContractError> {
    if path.is_empty() || path.chars().any(char::is_control) {
        Err(error)
    } else {
        Ok(())
    }
}

fn validate_importer_id(importer_id: &str) -> Result<(), ImportFailureContractError> {
    if importer_id.is_empty()
        || !importer_id.is_ascii()
        || !importer_id.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
    {
        Err(ImportFailureContractError::InvalidImporterId)
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/failure/mod.rs"]
mod tests;
