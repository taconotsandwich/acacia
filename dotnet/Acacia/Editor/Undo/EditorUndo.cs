namespace Acacia.Editor.Undo;

/// <summary>Undo facade. Persistent editor changes should enter through this operation model.</summary>
public static class EditorUndo
{
    public static bool CanUndo => EditorApi.Invoke<bool>(RouteIds.EDITOR_SESSION_UNDO_CAN_UNDO);

    public static bool CanRedo => EditorApi.Invoke<bool>(RouteIds.EDITOR_SESSION_UNDO_CAN_REDO);

    public static string? NextUndoLabel => EditorApi.Invoke<string?>(RouteIds.EDITOR_SESSION_UNDO_NEXT_UNDO_LABEL);

    public static string? NextRedoLabel => EditorApi.Invoke<string?>(RouteIds.EDITOR_SESSION_UNDO_NEXT_REDO_LABEL);

    /// <summary>
    /// Open an undo operation scope: every journaled edit until its matching
    /// end lands in one undo step under <paramref name="label"/>. Scopes nest,
    /// and only the outermost one makes the step. Undo and redo are refused
    /// while a scope is open.
    /// </summary>
    public static OperationScope BeginOperationScope(string label) =>
        new(
            EditorApi.Invoke<ulong>(RouteIds.EDITOR_SESSION_UNDO_BEGIN_OPERATION_SCOPE, EditorApi.Arg("label", label)),
            label
        );

    /// <summary>
    /// End <paramref name="scope"/>, which must be the innermost open scope.
    /// Ending a scope twice is an error.
    /// </summary>
    public static void EndOperationScope(OperationScope scope) =>
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_UNDO_END_OPERATION_SCOPE, EditorApi.Arg("id", scope?.Id));

    internal static void AbortOperationScope(OperationScope scope) =>
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_UNDO_ABORT_OPERATION_SCOPE, EditorApi.Arg("id", scope?.Id));

    /// <summary>Apply <paramref name="operation"/> as one undo step under its label.</summary>
    public static void Execute(EditorOperation operation) =>
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_UNDO_EXECUTE, EditorApi.Arg("operation", operation));

    /// <summary>
    /// Record an edit the caller already applied as one undo step under the label of
    /// <paramref name="operation"/>, without applying it again. A world operation is refused unless its
    /// redo, run from the state its previous values put back, gives the world as it is. An asset operation
    /// is refused unless the project's files hold the edit and the asset registry does not: Record brings
    /// the registry to the files, imports the source an import or reimport names, and writes the labels
    /// of a label operation.
    /// </summary>
    public static void Record(EditorOperation operation) =>
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_UNDO_RECORD, EditorApi.Arg("operation", operation));

    public static void Undo() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_UNDO_UNDO);

    public static void Redo() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_UNDO_REDO);

    public static void Clear() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_UNDO_CLEAR);
}
