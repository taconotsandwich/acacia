use acacia_asset::{ImportTarget, ImporterRequest};
use acacia_import_protocol::{
    ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase,
};

pub(super) fn unavailable(
    target: &ImportTarget,
    importer_id: &str,
    request: &ImporterRequest,
    message: impl std::fmt::Display,
) -> ImportFailure {
    request_failure(
        target,
        importer_id,
        request,
        ImportFailureKind::ImporterUnavailable,
        message,
    )
}

pub(super) fn timed_out(
    target: &ImportTarget,
    importer_id: &str,
    request: &ImporterRequest,
    message: impl std::fmt::Display,
) -> ImportFailure {
    request_failure(
        target,
        importer_id,
        request,
        ImportFailureKind::TimedOut,
        message,
    )
}

fn request_failure(
    target: &ImportTarget,
    importer_id: &str,
    request: &ImporterRequest,
    kind: ImportFailureKind,
    message: impl std::fmt::Display,
) -> ImportFailure {
    let (phase, context) = match request {
        ImporterRequest::ValidateSettings(_) => (
            ImportFailurePhase::Analysis,
            ImportFailureContext::Importer {
                importer_id: importer_id.to_string(),
            },
        ),
        ImporterRequest::Analyze(request) => (
            ImportFailurePhase::Analysis,
            ImportFailureContext::Source {
                source_path: request.source_path().to_string(),
                source_key: Some(request.source_key().clone()),
                asset_id: Some(request.asset_id()),
                importer_id: Some(importer_id.to_string()),
            },
        ),
        ImporterRequest::Execute(request) => (
            ImportFailurePhase::Execution,
            ImportFailureContext::Action {
                source_path: request.source_path().to_string(),
                action: Box::new(request.identity().clone()),
            },
        ),
    };
    ImportFailure::new(phase, kind, target.clone(), context, message.to_string())
        .expect("worker transport failure fields must satisfy the import failure contract")
}

pub(super) fn invalid_invocation(
    worker_target: &ImportTarget,
    importer_id: &str,
    request: &ImporterRequest,
    message: impl Into<String>,
) -> ImportFailure {
    let (target, phase, context) = match request {
        ImporterRequest::ValidateSettings(_) => (
            worker_target.clone(),
            ImportFailurePhase::Analysis,
            ImportFailureContext::Importer {
                importer_id: importer_id.to_string(),
            },
        ),
        ImporterRequest::Analyze(request) => (
            worker_target.clone(),
            ImportFailurePhase::Analysis,
            ImportFailureContext::Source {
                source_path: request.source_path().to_string(),
                source_key: Some(request.source_key().clone()),
                asset_id: Some(request.asset_id()),
                importer_id: Some(importer_id.to_string()),
            },
        ),
        ImporterRequest::Execute(request) => (
            request.target().clone(),
            ImportFailurePhase::Execution,
            ImportFailureContext::Action {
                source_path: request.source_path().to_string(),
                action: Box::new(request.identity().clone()),
            },
        ),
    };
    ImportFailure::new(
        phase,
        ImportFailureKind::InvalidAction,
        target,
        context,
        message,
    )
    .expect("invalid worker invocation must form a structured import failure")
}
