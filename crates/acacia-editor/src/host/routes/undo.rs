use crate::session::{EditorCommandResult, EditorSession};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::UndoRoute,
};

use crate::host::{
    queries::session as snapshot_queries,
    route_args::{integer_arg, string_arg},
    values::command_response,
};

mod asset_records;
mod operations;
mod world_records;

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: UndoRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    if matches!(
        route,
        UndoRoute::UndoEditorUndoExecute | UndoRoute::UndoEditorUndoRecord | UndoRoute::UndoEditorUndoClear
    ) && (host.play_session_state().is_active() || host.play_backend_active())
    {
        return EditorHostResponse::error(
            EditorHostErrorKind::State,
            "Editor undo commands are refused while Play is active. Stop Play first.",
        );
    }
    match route {
        UndoRoute::UndoEditorUndoExecute => operations::execute(host, request),
        UndoRoute::UndoEditorUndoRecord => operations::record(host, request),
        UndoRoute::UndoEditorUndoClear => command_response(host.clear_undo_history(), None),
        UndoRoute::UndoEditorUndoCanUndo => snapshot_queries::can_undo(&host.snapshot()),
        UndoRoute::UndoEditorUndoCanRedo => snapshot_queries::can_redo(&host.snapshot()),
        UndoRoute::UndoEditorUndoNextUndoLabel => snapshot_queries::next_undo_label(&host.snapshot()),
        UndoRoute::UndoEditorUndoNextRedoLabel => snapshot_queries::next_redo_label(&host.snapshot()),
        UndoRoute::UndoEditorUndoUndo => command_response(host.undo(), None),
        UndoRoute::UndoEditorUndoRedo => command_response(host.redo(), None),
        UndoRoute::UndoEditorUndoBeginOperationScope => match string_arg(request, "label") {
            Ok(label) => {
                let id = host.begin_operation_scope(&label);
                command_response(
                    EditorCommandResult::succeeded(
                        format!("Undo operation scope '{label}' began."),
                        "history",
                        Vec::new(),
                    ),
                    Some(EditorHostValue::U64(id)),
                )
            }
            Err(response) => response,
        },
        UndoRoute::UndoEditorUndoEndOperationScope => match integer_arg::<u64>(request, "id") {
            Ok(id) => command_response(host.end_operation_scope(id), None),
            Err(response) => response,
        },
        UndoRoute::UndoEditorUndoAbortOperationScope => match integer_arg::<u64>(request, "id") {
            Ok(id) => command_response(host.abort_operation_scope_id(id), None),
            Err(response) => response,
        },
    }
}
