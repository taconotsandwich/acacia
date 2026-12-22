route_group! {
    pub enum UndoRoute;
    pub static ROUTES;
    UNDO_EDITOR_UNDO_EXECUTE => UndoEditorUndoExecute {
        api: "Acacia.Editor.Undo.EditorUndo.Execute",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoExecute)),
        description: "Apply an editor operation through its journaled edit handler as one undo step.",
        arguments: [
            ("operation", "object EditorOperation", true, "Operation kind, label, and edit arguments."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::History],
        notes: ["Joins an open operation scope. Operations without an undo-capable edit handler are refused."],
    }
    UNDO_EDITOR_UNDO_RECORD => UndoEditorUndoRecord {
        api: "Acacia.Editor.Undo.EditorUndo.Record",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoRecord)),
        description: "Record an already-applied world edit with its supplied undo and redo data.",
        arguments: [
            ("operation", "object EditorOperation", true, "Operation with complete previous and new values."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::History],
        notes: ["Validates on detached state, without applying the edit again. Joins an open operation scope. Refuses operations without a complete inverse."],
    }
    UNDO_EDITOR_UNDO_CLEAR => UndoEditorUndoClear {
        api: "Acacia.Editor.Undo.EditorUndo.Clear",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoClear)),
        description: "Clear undo and redo while preserving the current editor state.",
        arguments: [],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::History],
        notes: ["Refused while an operation scope is open; end the scope first."],
    }
    UNDO_EDITOR_UNDO_CAN_UNDO => UndoEditorUndoCanUndo {
        api: "Acacia.Editor.Undo.EditorUndo.CanUndo",
        kind: Query,
        scope: Session,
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
        scope: Session,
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
        scope: Session,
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
        scope: Session,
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
        scope: Session,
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
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoRedo)),
        description: "Run one redo operation.",
        arguments: [
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::World, crate::routes::RefreshTarget::Selection, crate::routes::RefreshTarget::Inspector],
        notes: [],
    }
    UNDO_EDITOR_UNDO_BEGIN_OPERATION_SCOPE => UndoEditorUndoBeginOperationScope {
        api: "Acacia.Editor.Undo.EditorUndo.BeginOperationScope",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoBeginOperationScope)),
        description: "Open an undo operation scope: every journaled edit until its matching end lands in one undo step under the label. Returns the scope id.",
        arguments: [
            ("label", "string", true, "Label of the undo step."),
        ],
        result: "u64 scope id",
        requirements: [],
        refresh: [],
        notes: ["Scopes nest: only the outermost one makes the step, and inner labels are ignored. A scope that records nothing makes no step. Undo and redo are refused while a scope is open. A scope still open when the editor extension code that began it returns, or when that code reloads, is closed by the session and reported in the Console."],
    }
    UNDO_EDITOR_UNDO_END_OPERATION_SCOPE => UndoEditorUndoEndOperationScope {
        api: "Acacia.Editor.Undo.EditorUndo.EndOperationScope",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Undo(UndoRoute::UndoEditorUndoEndOperationScope)),
        description: "End an undo operation scope. Ending the outermost scope records what it collected as one undo step.",
        arguments: [
            ("id", "u64", true, "Scope id the begin route returned."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::History],
        notes: ["Errors when the scope is not the innermost open one, was never begun, or already ended."],
    }
}
