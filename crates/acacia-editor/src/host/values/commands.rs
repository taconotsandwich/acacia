use crate::{
    host::{EditorHostError, EditorHostErrorKind, EditorHostResponse, EditorHostValue},
    service::{EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus},
};

pub(crate) fn command_response(
    result: EditorCommandResult,
    value: Option<EditorHostValue>,
) -> EditorHostResponse {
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

fn command_error_kind(kind: &EditorCommandErrorKind) -> EditorHostErrorKind {
    match kind {
        EditorCommandErrorKind::Project => EditorHostErrorKind::Project,
        EditorCommandErrorKind::State => EditorHostErrorKind::State,
        EditorCommandErrorKind::Asset => EditorHostErrorKind::Asset,
        EditorCommandErrorKind::Validation => EditorHostErrorKind::Validation,
        EditorCommandErrorKind::ExternalTool => EditorHostErrorKind::ExternalTool,
        EditorCommandErrorKind::Io => EditorHostErrorKind::Io,
        EditorCommandErrorKind::Unknown => EditorHostErrorKind::HostFailure,
    }
}

pub(crate) fn project_error_response(
    prefix: &str,
    err: crate::project::EditorProjectError,
) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::Project, format!("{prefix}: {err}"))
}
