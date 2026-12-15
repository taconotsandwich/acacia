using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

/// <summary>Undo facade. Persistent editor changes should enter through this operation model.</summary>
public static class EditorUndo
{
    public static bool CanUndo => EditorApi.Invoke<bool>(EditorRoutes.UNDO_EDITOR_UNDO_CAN_UNDO);

    public static bool CanRedo => EditorApi.Invoke<bool>(EditorRoutes.UNDO_EDITOR_UNDO_CAN_REDO);

    public static string? NextUndoLabel => EditorApi.Invoke<string?>(EditorRoutes.UNDO_EDITOR_UNDO_NEXT_UNDO_LABEL);

    public static string? NextRedoLabel => EditorApi.Invoke<string?>(EditorRoutes.UNDO_EDITOR_UNDO_NEXT_REDO_LABEL);

    /// <summary>
    /// Open an undo operation scope: every journaled edit until its matching
    /// end lands in one undo step under <paramref name="label"/>. Scopes nest,
    /// and only the outermost one makes the step. Undo and redo are refused
    /// while a scope is open.
    /// </summary>
    public static OperationScope BeginOperationScope(string label) =>
        new(
            EditorApi.Invoke<ulong>(EditorRoutes.UNDO_EDITOR_UNDO_BEGIN_OPERATION_SCOPE, EditorApi.Arg("label", label)),
            label);

    /// <summary>
    /// End <paramref name="scope"/>, which must be the innermost open scope.
    /// Ending a scope twice is an error.
    /// </summary>
    public static void EndOperationScope(OperationScope scope) =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_END_OPERATION_SCOPE, EditorApi.Arg("id", scope?.Id));

    public static void Execute(EditorOperation operation) =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_EXECUTE, EditorApi.Arg("operation", operation));

    public static void Record(EditorOperation operation) =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_RECORD, EditorApi.Arg("operation", operation));

    public static void Undo() =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_UNDO);

    public static void Redo() =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_REDO);

    public static void Clear() =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_CLEAR);
}
