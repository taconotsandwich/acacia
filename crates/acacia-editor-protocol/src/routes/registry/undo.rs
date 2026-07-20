route_group! {
    pub enum UndoRoute;
    pub static ROUTES;
    UNDO_EDITOR_UNDO_CAN_UNDO => UndoEditorUndoCanUndo {
        api: "Acacia.Editor.Undo.EditorUndo.CanUndo",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoCanUndo)),
        description: "Return whether undo is available.",
        arguments: [
        ],
        result: "bool",
        requirements: [],
        refresh: [],
        notes: [],
    }
    UNDO_EDITOR_UNDO_CAN_REDO => UndoEditorUndoCanRedo {
        api: "Acacia.Editor.Undo.EditorUndo.CanRedo",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoCanRedo)),
        description: "Return whether redo is available.",
        arguments: [
        ],
        result: "bool",
        requirements: [],
        refresh: [],
        notes: [],
    }
    UNDO_EDITOR_UNDO_NEXT_UNDO_LABEL => UndoEditorUndoNextUndoLabel {
        api: "Acacia.Editor.Undo.EditorUndo.NextUndoLabel",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoNextUndoLabel)),
        description: "Return the next undo command label.",
        arguments: [
        ],
        result: "string | null",
        requirements: [],
        refresh: [],
        notes: [],
    }
    UNDO_EDITOR_UNDO_NEXT_REDO_LABEL => UndoEditorUndoNextRedoLabel {
        api: "Acacia.Editor.Undo.EditorUndo.NextRedoLabel",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoNextRedoLabel)),
        description: "Return the next redo command label.",
        arguments: [
        ],
        result: "string | null",
        requirements: [],
        refresh: [],
        notes: [],
    }
    UNDO_EDITOR_UNDO_UNDO => UndoEditorUndoUndo {
        api: "Acacia.Editor.Undo.EditorUndo.Undo",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoUndo)),
        description: "Run one undo operation.",
        arguments: [
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Selection, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    UNDO_EDITOR_UNDO_REDO => UndoEditorUndoRedo {
        api: "Acacia.Editor.Undo.EditorUndo.Redo",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoRedo)),
        description: "Run one redo operation.",
        arguments: [
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Selection, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
}
