use crate::host::{
    command_response, nullable_string_response, EditorHost, EditorHostRequest, EditorHostResponse,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Undo.EditorUndo.CanUndo" => Some(EditorHostResponse::success(Some(
            host.service.snapshot().can_undo.into(),
        ))),
        "Acacia.Editor.Undo.EditorUndo.CanRedo" => Some(EditorHostResponse::success(Some(
            host.service.snapshot().can_redo.into(),
        ))),
        "Acacia.Editor.Undo.EditorUndo.NextUndoLabel" => {
            Some(nullable_string_response(host.service.snapshot().undo_label))
        }
        "Acacia.Editor.Undo.EditorUndo.NextRedoLabel" => {
            Some(nullable_string_response(host.service.snapshot().redo_label))
        }
        "Acacia.Editor.Undo.EditorUndo.Undo" => Some(command_response(host.service.undo(), None)),
        "Acacia.Editor.Undo.EditorUndo.Redo" => Some(command_response(host.service.redo(), None)),
        _ => None,
    }
}
