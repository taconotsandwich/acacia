use super::route_descriptor;
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {
        "Acacia.Editor.Undo.EditorUndo.CanUndo" => route_descriptor(
            route,
            "query",
            "Return whether undo is available.",
            Vec::new(),
            "bool",
            Vec::new(),
        ),

        "Acacia.Editor.Undo.EditorUndo.CanRedo" => route_descriptor(
            route,
            "query",
            "Return whether redo is available.",
            Vec::new(),
            "bool",
            Vec::new(),
        ),

        "Acacia.Editor.Undo.EditorUndo.NextUndoLabel" => route_descriptor(
            route,
            "query",
            "Return the next undo command label.",
            Vec::new(),
            "string | null",
            Vec::new(),
        ),

        "Acacia.Editor.Undo.EditorUndo.NextRedoLabel" => route_descriptor(
            route,
            "query",
            "Return the next redo command label.",
            Vec::new(),
            "string | null",
            Vec::new(),
        ),

        "Acacia.Editor.Undo.EditorUndo.Undo" => route_descriptor(
            route,
            "command",
            "Run one undo operation.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Undo.EditorUndo.Redo" => route_descriptor(
            route,
            "command",
            "Run one redo operation.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        _ => return None,
    };
    Some(descriptor)
}
