use crate::session::{EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus};
use acacia_editor_protocol::{EditorHostError, EditorHostErrorKind, EditorHostResponse, EditorHostValue};

pub fn command_response(result: EditorCommandResult, value: Option<EditorHostValue>) -> EditorHostResponse {
    if result.status == EditorCommandStatus::Failed {
        return EditorHostResponse {
            value: None,
            error: Some(EditorHostError {
                kind: result
                    .error_kind
                    .as_ref()
                    .map(command_error_kind)
                    .unwrap_or(EditorHostErrorKind::HostFailure),
                message: result.message,
            }),
            message: String::new(),
            refresh_hints: result
                .refresh_hints
                .into_iter()
                .map(|hint| format!("{hint:?}"))
                .collect(),
        };
    }

    EditorHostResponse {
        value,
        error: None,
        message: result.message,
        refresh_hints: result
            .refresh_hints
            .into_iter()
            .map(|hint| format!("{hint:?}"))
            .collect(),
    }
}

/// The kind a job fails with when a route's work ended in an error of `kind`.
pub fn job_error_kind(kind: &EditorHostErrorKind) -> EditorCommandErrorKind {
    match kind {
        EditorHostErrorKind::Project => EditorCommandErrorKind::Project,
        EditorHostErrorKind::State => EditorCommandErrorKind::State,
        EditorHostErrorKind::Asset => EditorCommandErrorKind::Asset,
        EditorHostErrorKind::Validation | EditorHostErrorKind::InvalidArguments => EditorCommandErrorKind::Validation,
        EditorHostErrorKind::ExternalTool => EditorCommandErrorKind::ExternalTool,
        EditorHostErrorKind::IO => EditorCommandErrorKind::IO,
        EditorHostErrorKind::HostFailure | EditorHostErrorKind::MissingRoute => EditorCommandErrorKind::Unknown,
    }
}

fn command_error_kind(kind: &EditorCommandErrorKind) -> EditorHostErrorKind {
    match kind {
        EditorCommandErrorKind::Project => EditorHostErrorKind::Project,
        EditorCommandErrorKind::State => EditorHostErrorKind::State,
        EditorCommandErrorKind::Asset => EditorHostErrorKind::Asset,
        EditorCommandErrorKind::Validation => EditorHostErrorKind::Validation,
        EditorCommandErrorKind::ExternalTool => EditorHostErrorKind::ExternalTool,
        EditorCommandErrorKind::IO => EditorHostErrorKind::IO,
        EditorCommandErrorKind::Unknown => EditorHostErrorKind::HostFailure,
    }
}
