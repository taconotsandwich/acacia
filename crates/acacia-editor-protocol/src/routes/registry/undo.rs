route_group! {
    pub enum UndoRoute;
    pub static ROUTES;
    EDITOR_SESSION_UNDO_EXECUTE => UndoEditorUndoExecute {
        api: "Acacia.Editor.Session.Undo.Execute",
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
    EDITOR_SESSION_UNDO_RECORD => UndoEditorUndoRecord {
        api: "Acacia.Editor.Session.Undo.Record",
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
    EDITOR_SESSION_UNDO_CLEAR => UndoEditorUndoClear {
        api: "Acacia.Editor.Session.Undo.Clear",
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
    EDITOR_SESSION_UNDO_CAN_UNDO => UndoEditorUndoCanUndo {
        api: "Acacia.Editor.Session.Undo.CanUndo",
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
    EDITOR_SESSION_UNDO_CAN_REDO => UndoEditorUndoCanRedo {
        api: "Acacia.Editor.Session.Undo.CanRedo",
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
    EDITOR_SESSION_UNDO_NEXT_UNDO_LABEL => UndoEditorUndoNextUndoLabel {
        api: "Acacia.Editor.Session.Undo.NextUndoLabel",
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
    EDITOR_SESSION_UNDO_NEXT_REDO_LABEL => UndoEditorUndoNextRedoLabel {
        api: "Acacia.Editor.Session.Undo.NextRedoLabel",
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
    EDITOR_SESSION_UNDO_UNDO => UndoEditorUndoUndo {
        api: "Acacia.Editor.Session.Undo.Undo",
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
    EDITOR_SESSION_UNDO_REDO => UndoEditorUndoRedo {
        api: "Acacia.Editor.Session.Undo.Redo",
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
    EDITOR_SESSION_UNDO_BEGIN_OPERATION_SCOPE => UndoEditorUndoBeginOperationScope {
        api: "Acacia.Editor.Session.Undo.BeginOperationScope",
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
    EDITOR_SESSION_UNDO_END_OPERATION_SCOPE => UndoEditorUndoEndOperationScope {
        api: "Acacia.Editor.Session.Undo.EndOperationScope",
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
