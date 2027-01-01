namespace Acacia.Editor.Graphs;

/// <summary>Identity of one node in a graph document.</summary>
public readonly record struct GraphNodeId(Guid Value) : IComparable<GraphNodeId>
{
    public static GraphNodeId Empty => default;

    public bool IsEmpty => Value == Guid.Empty;

    public static GraphNodeId New() => new(Guid.NewGuid());

    public int CompareTo(GraphNodeId other) => Value.CompareTo(other.Value);

    public override string ToString() => Value.ToString("D");

    internal static GraphNodeId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphNodeId id)
    {
        bool parsed = Guid.TryParse(value, out var guid);
        id = new GraphNodeId(guid);
        return parsed;
    }
}
