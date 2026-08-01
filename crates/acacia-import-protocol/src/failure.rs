use std::fmt;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAnalyzeRequest, ImportTarget, ImporterRequest,
};
use acacia_core::AssetId;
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(try_from = "ImportFailureFields", into = "ImportFailureFields")]
pub struct ImportFailure {
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    target: ImportTarget,
    // Boxed: failures travel as the `Err` half of most import results, so the
    // context stays behind a pointer to keep those results small.
    context: Box<ImportFailureContext>,
    message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportFailureFields {
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    target: ImportTarget,
    context: ImportFailureContext,
    message: String,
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
        if let ImportFailureContext::Action { action, .. } = &context {
            if action.target() != &target {
                return Err(ImportFailureContractError::ActionTargetMismatch);
            }
        }
        Ok(Self {
            phase,
            kind,
            target,
            context: Box::new(context),
            message,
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
}

impl TryFrom<ImportFailureFields> for ImportFailure {
    type Error = ImportFailureContractError;

    fn try_from(fields: ImportFailureFields) -> Result<Self, Self::Error> {
        Self::new(
            fields.phase,
            fields.kind,
            fields.target,
            fields.context,
            fields.message,
        )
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
    }
}

impl Eq for ImportFailure {}

impl fmt::Display for ImportFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "import {} failed for '{}': {}",
            self.phase,
            self.context.label(),
            self.message
        )
    }
}

impl std::error::Error for ImportFailure {}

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
            if let Some(source_key) = source_key {
                if source_key.scheme() != "project" || source_key.fragment().is_some() {
                    return Err(ImportFailureContractError::InvalidSourceKey);
                }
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
mod tests {
    use super::*;
    use acacia_asset::{
        hash_bytes, ImportPrimaryInput, ImportRole, ImporterActionIdentity, ImporterImplementation,
        ImporterSettings,
    };

    #[test]
    fn wire_round_trip_preserves_structured_fields() {
        let failure = ImportFailure::new(
            ImportFailurePhase::Execution,
            ImportFailureKind::ImporterRejected,
            ImportTarget::default(),
            ImportFailureContext::Source {
                source_path: "assets/model.glb".to_string(),
                source_key: None,
                asset_id: None,
                importer_id: Some("gltf".to_string()),
            },
            "decoder rejected input",
        )
        .unwrap();

        let encoded = serde_json::to_value(&failure).unwrap();
        assert_eq!(encoded["phase"], "execution");
        assert_eq!(encoded["kind"], "importer_rejected");
        assert!(encoded.get("target").is_some());
        assert_eq!(encoded["context"]["scope"], "source");

        let decoded: ImportFailure = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, failure);
    }

    #[test]
    fn timeout_failure_kind_uses_its_exact_wire_value() {
        let encoded = serde_json::to_value(ImportFailureKind::TimedOut).unwrap();

        assert_eq!(encoded, serde_json::json!("timed_out"));
        assert_eq!(
            serde_json::from_value::<ImportFailureKind>(encoded).unwrap(),
            ImportFailureKind::TimedOut
        );
        assert_eq!(ImportFailureKind::TimedOut.as_str(), "timed_out");
    }

    #[test]
    fn wire_contract_rejects_unknown_fields() {
        let encoded = serde_json::json!({
            "phase": "analysis",
            "kind": "invalid_input",
            "target": ImportTarget::default(),
            "context": {
                "scope": "project",
                "project_root": "/project"
            },
            "message": "bad source",
            "detail": "unexpected field"
        });

        assert!(serde_json::from_value::<ImportFailure>(encoded).is_err());
    }

    #[test]
    fn wire_contract_rejects_empty_and_noncanonical_context_fields() {
        let invalid_messages = [
            serde_json::json!({
                "phase": "analysis",
                "kind": "invalid_input",
                "target": ImportTarget::default(),
                "context": {
                    "scope": "project",
                    "project_root": "/project"
                },
                "message": ""
            }),
            serde_json::json!({
                "phase": "analysis",
                "kind": "importer_unavailable",
                "target": ImportTarget::default(),
                "context": {
                    "scope": "importer",
                    "importer_id": "Bad Importer"
                },
                "message": "unknown importer"
            }),
            serde_json::json!({
                "phase": "preparation",
                "kind": "invalid_input",
                "target": ImportTarget::default(),
                "context": {
                    "scope": "source",
                    "source_path": "",
                    "source_key": null,
                    "asset_id": null,
                    "importer_id": null
                },
                "message": "empty source"
            }),
        ];

        for encoded in invalid_messages {
            assert!(serde_json::from_value::<ImportFailure>(encoded).is_err());
        }
    }

    #[test]
    fn action_context_requires_the_exact_failure_target() {
        let action_target = ImportTarget::default();
        let source_key = AssetKey::project("assets/model.glb").unwrap();
        let primary = ImportPrimaryInput::new(
            source_key.deterministic_id(),
            source_key,
            hash_bytes(b"model"),
        )
        .unwrap();
        let importer = ImporterActionIdentity::new(
            "gltf",
            "gltf-v1",
            "model",
            "acacia-render3d",
            "acacia-test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap();
        let action = ImportActionIdentity::new(
            primary,
            Vec::new(),
            Vec::new(),
            ImporterSettings::empty(),
            action_target,
            importer,
        )
        .unwrap();
        let other_target = ImportTarget::standard("android", ImportRole::Client).unwrap();

        assert_eq!(
            ImportFailure::new(
                ImportFailurePhase::Execution,
                ImportFailureKind::InvalidOutput,
                other_target,
                ImportFailureContext::Action {
                    source_path: "/project/assets/model.glb".to_string(),
                    action: Box::new(action),
                },
                "wrong target",
            )
            .unwrap_err(),
            ImportFailureContractError::ActionTargetMismatch
        );
    }
}
