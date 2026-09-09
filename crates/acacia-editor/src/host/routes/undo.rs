use crate::session::EditorSession;
use acacia_editor_protocol::{routes::UndoRoute, EditorHostRequest, EditorHostResponse};

use crate::host::{command_response, queries::session as snapshot_queries};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: UndoRoute,
    _request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        UndoRoute::UndoEditorUndoCanUndo => snapshot_queries::can_undo(&host.snapshot()),
        UndoRoute::UndoEditorUndoCanRedo => snapshot_queries::can_redo(&host.snapshot()),
        UndoRoute::UndoEditorUndoNextUndoLabel => {
            snapshot_queries::next_undo_label(&host.snapshot())
        }
        UndoRoute::UndoEditorUndoNextRedoLabel => {
            snapshot_queries::next_redo_label(&host.snapshot())
        }
        UndoRoute::UndoEditorUndoUndo => command_response(host.undo(), None),
        UndoRoute::UndoEditorUndoRedo => command_response(host.redo(), None),
    }
}
