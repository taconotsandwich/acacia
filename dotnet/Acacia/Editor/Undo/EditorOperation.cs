namespace Acacia.Editor.Undo;

/// <summary>Base type for persistent editor mutations. The editor defines every kind of operation.</summary>
public abstract record EditorOperation
{
    private protected EditorOperation(string label) => Label = label;

    public string Label { get; init; }

    public abstract EditorOperationKind Kind { get; }
}
