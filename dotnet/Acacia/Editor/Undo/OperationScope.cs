namespace Acacia.Editor.Undo;

/// <summary>
/// An open undo operation scope. Every journaled edit until it closes belongs to one undo step under
/// <see cref="Label"/>. <see cref="Complete"/> keeps the edits as that step; disposing the scope without
/// it, as an exception does, rolls them back.
/// </summary>
/// <example>
/// <code>
/// using var scope = EditorUndo.BeginOperationScope("Add lamp");
/// var lamp = WorldNodes.CreateNode(new NodeCreateOptions("Lamp", NodeDimension.D3));
/// Inspector.AttachComponent(lamp, ComponentTypes.PointLight3D);
/// scope.Complete();
/// </code>
/// </example>
public sealed class OperationScope : IDisposable
{
    private bool _closed;

    internal OperationScope(ulong id, string label)
    {
        Id = id;
        Label = label;
    }

    /// <summary>The id the editor gave the scope when it began.</summary>
    public ulong Id { get; }

    public string Label { get; }

    /// <summary>
    /// Keep the scope's edits and close it, which must be the innermost open scope. The outermost scope
    /// then becomes one undo step.
    /// </summary>
    /// <exception cref="InvalidOperationException">The scope already closed.</exception>
    public void Complete()
    {
        if (_closed)
            throw new InvalidOperationException($"Undo operation scope '{Label}' already closed.");
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_UNDO_END_OPERATION_SCOPE, EditorApi.Arg("id", Id));
        _closed = true;
    }

    /// <summary>
    /// Close the scope. Without <see cref="Complete"/> first, its edits are rolled back, no undo step is
    /// made, and the Console shows a warning.
    /// </summary>
    public void Dispose()
    {
        if (_closed)
            return;
        EditorReports.Warn(
            $"Undo operation scope '{Label}' was disposed without Complete(), so its edits were rolled back."
        );
        try
        {
            Abort();
        }
        catch (EditorHostException error)
        {
            // An exception thrown here would hide the one that left the scope.
            EditorReports.Error($"Undo operation scope '{Label}' could not be rolled back: {error.Message}");
        }
    }

    /// <summary>Roll the scope's edits back and close it, as a cancelled gesture does.</summary>
    internal void Abort()
    {
        if (_closed)
            return;
        _closed = true;
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_UNDO_ABORT_OPERATION_SCOPE, EditorApi.Arg("id", Id));
    }
}
