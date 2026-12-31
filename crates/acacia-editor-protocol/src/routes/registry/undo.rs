route_group! {
    pub enum UndoRoute in Undo;
    pub static ROUTES;
    EDITOR_SESSION_UNDO_EXECUTE => UndoEditorUndoExecute {
        api: "Acacia.Editor.Session.Undo.Execute",
        kind: Command,
        scope: Session,
        agent: true,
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
        agent: true,
        description: "Record an edit the caller already applied as one undo step, without applying it again.",
        arguments: [
            ("operation", "object EditorOperation", true, "Operation with what its kind needs to undo it."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::History],
        notes: [
            "A world kind carries its previous and new values, CreateNode the node it made, and DeleteNode, \
             ReparentNode and RemoveComponent the previousSnapshot WorldNodes.Capture gave before the edit. Its \
             redo runs on detached state and must give the current world.",
            "An asset kind is refused unless the project's files hold the edit and the registry does not. \
             RenameAsset and MoveAsset bring the registry to the file, DeleteAsset keeps its previousBytes for \
             undo, ImportAsset and ReimportAsset import the source, and SetAssetLabels writes the labels.",
            "Joins an open operation scope.",
        ],
    }
    EDITOR_SESSION_UNDO_CLEAR => UndoEditorUndoClear {
        api: "Acacia.Editor.Session.Undo.Clear",
        kind: Command,
        scope: Session,
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: true,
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
        agent: false,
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
        agent: false,
        description: "End an undo operation scope. Ending the outermost scope records what it collected as one undo step.",
        arguments: [
            ("id", "u64", true, "Scope id the begin route returned."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::History],
        notes: ["Errors when the scope is not the innermost open one, was never begun, or already ended."],
    }
    EDITOR_SESSION_UNDO_ABORT_OPERATION_SCOPE => UndoEditorUndoAbortOperationScope {
        api: "Acacia.Editor.Session.Undo.AbortOperationScope",
        kind: Command,
        scope: Session,
        agent: false,
        description: "Abort an undo operation scope, rolling back every edit recorded inside it \
            without creating an undo or redo step.",
        arguments: [
            ("id", "u64", true, "Scope id the begin route returned."),
        ],
        result: "command result",
        requirements: [],
        refresh: [
            crate::routes::RefreshTarget::World,
            crate::routes::RefreshTarget::Assets,
            crate::routes::RefreshTarget::Selection,
            crate::routes::RefreshTarget::Inspector,
            crate::routes::RefreshTarget::History,
        ],
        notes: ["Errors when the scope is not the innermost open one, was never begun, or already ended."],
    }
}
