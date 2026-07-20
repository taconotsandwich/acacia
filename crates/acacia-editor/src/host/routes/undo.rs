use crate::session::EditorSession;
use acacia_editor_protocol::{routes::UndoRoute, EditorHostRequest, EditorHostResponse};

use crate::host::{command_response, nullable_string_response};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: UndoRoute,
    _request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        UndoRoute::UndoEditorUndoCanUndo => {
            EditorHostResponse::success(Some(host.snapshot().can_undo.into()))
        }
        UndoRoute::UndoEditorUndoCanRedo => {
            EditorHostResponse::success(Some(host.snapshot().can_redo.into()))
        }
        UndoRoute::UndoEditorUndoNextUndoLabel => {
            nullable_string_response(host.snapshot().undo_label)
        }
        UndoRoute::UndoEditorUndoNextRedoLabel => {
            nullable_string_response(host.snapshot().redo_label)
        }
        UndoRoute::UndoEditorUndoUndo => command_response(host.undo(), None),
        UndoRoute::UndoEditorUndoRedo => command_response(host.redo(), None),
    }
}
