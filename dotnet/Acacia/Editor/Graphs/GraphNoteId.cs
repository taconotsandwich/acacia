namespace Acacia.Editor.Graphs;

/// <summary>Identity of one note in a graph document.</summary>
public readonly record struct GraphNoteId(Guid Value) : IComparable<GraphNoteId>
{
    public static GraphNoteId Empty => default;

    public bool IsEmpty => Value == Guid.Empty;

    public static GraphNoteId New() => new(Guid.NewGuid());

    public int CompareTo(GraphNoteId other) => Value.CompareTo(other.Value);

    public override string ToString() => Value.ToString("D");

    internal static GraphNoteId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphNoteId id)
    {
        bool parsed = Guid.TryParse(value, out var guid);
        id = new GraphNoteId(guid);
        return parsed;
    }
}
