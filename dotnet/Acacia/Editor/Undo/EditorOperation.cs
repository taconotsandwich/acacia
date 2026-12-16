namespace Acacia.Editor.Undo;

/// <summary>Base type for persistent editor mutations.</summary>
public abstract record EditorOperation(string Label)
{
    public abstract EditorOperationKind Kind { get; }
}
