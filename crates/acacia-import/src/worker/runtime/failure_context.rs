use std::path::{Path, PathBuf};

use acacia_asset::{ImportAnalyzeRequest, ImportExecuteRequest, ImportTarget, ImporterRequest};
use acacia_import_protocol::{
    ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase,
    NativeImporterArtifact,
};

use super::WorkerRuntimeInitializationError;

pub(super) fn exact_artifact_path(
    artifact: &NativeImporterArtifact,
) -> Result<PathBuf, WorkerRuntimeInitializationError> {
    let path = Path::new(artifact.library_path()).to_path_buf();
    if !path.is_absolute() {
        return Err(WorkerRuntimeInitializationError::RelativeArtifactPath {
            artifact_key: artifact.artifact_key().to_string(),
            path,
        });
    }
    let canonical = path.canonicalize().map_err(|source| {
        WorkerRuntimeInitializationError::ResolveArtifact {
            artifact_key: artifact.artifact_key().to_string(),
            path: path.clone(),
            source,
        }
    })?;
    if canonical != path {
        return Err(WorkerRuntimeInitializationError::NonCanonicalArtifactPath {
            artifact_key: artifact.artifact_key().to_string(),
            path,
            canonical,
        });
    }
    Ok(path)
}

pub(super) fn failure_scope(
    importer_id: &str,
    request: &ImporterRequest,
    worker_target: &ImportTarget,
) -> (ImportFailurePhase, ImportTarget, ImportFailureContext) {
    match request {
        ImporterRequest::ValidateSettings(_) => (
            ImportFailurePhase::Analysis,
            worker_target.clone(),
            ImportFailureContext::Importer {
                importer_id: importer_id.to_string(),
            },
        ),
        ImporterRequest::Analyze(request) => (
            ImportFailurePhase::Analysis,
            worker_target.clone(),
            ImportFailureContext::Source {
                source_path: request.source_path().to_string(),
                source_key: Some(request.source_key().clone()),
                asset_id: Some(request.asset_id()),
                importer_id: Some(importer_id.to_string()),
            },
        ),
        ImporterRequest::Execute(request) => (
            ImportFailurePhase::Execution,
            request.target().clone(),
            ImportFailureContext::Action {
                source_path: request.source_path().to_string(),
                action: Box::new(request.identity().clone()),
            },
        ),
    }
}

pub(super) fn source_failure(
    target: &ImportTarget,
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    importer_id: String,
    request: &ImportAnalyzeRequest,
    error: impl std::fmt::Display,
) -> ImportFailure {
    ImportFailure::new(
        phase,
        kind,
        target.clone(),
        ImportFailureContext::Source {
            source_path: request.source_path().to_string(),
            source_key: Some(request.source_key().clone()),
            asset_id: Some(request.asset_id()),
            importer_id: Some(importer_id),
        },
        error.to_string(),
    )
    .expect("worker analysis failure context must be valid")
}

pub(super) fn action_failure(
    target: &ImportTarget,
    kind: ImportFailureKind,
    request: &ImportExecuteRequest,
    error: impl std::fmt::Display,
) -> ImportFailure {
    ImportFailure::new(
        ImportFailurePhase::Execution,
        kind,
        target.clone(),
        ImportFailureContext::Action {
            source_path: request.source_path().to_string(),
            action: Box::new(request.identity().clone()),
        },
        error.to_string(),
    )
    .expect("validated worker action failure context must be valid")
}

pub(super) fn target_label(target: &ImportTarget) -> String {
    serde_json::to_string(target).expect("import target must serialize")
}
