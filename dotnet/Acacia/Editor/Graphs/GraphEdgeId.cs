namespace Acacia.Editor.Graphs;

/// <summary>Identity of one edge in a graph document.</summary>
public readonly record struct GraphEdgeId(Guid Value) : IComparable<GraphEdgeId>
{
    public static GraphEdgeId Empty => default;

    public bool IsEmpty => Value == Guid.Empty;

    public static GraphEdgeId New() => new(Guid.NewGuid());

    public int CompareTo(GraphEdgeId other) => Value.CompareTo(other.Value);

    public override string ToString() => Value.ToString("D");

    internal static GraphEdgeId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphEdgeId id)
    {
        bool parsed = Guid.TryParse(value, out var guid);
        id = new GraphEdgeId(guid);
        return parsed;
    }
}
