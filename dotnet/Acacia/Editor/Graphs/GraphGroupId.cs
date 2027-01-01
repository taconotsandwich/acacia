namespace Acacia.Editor.Graphs;

/// <summary>Identity of one group in a graph document.</summary>
public readonly record struct GraphGroupId(Guid Value) : IComparable<GraphGroupId>
{
    public static GraphGroupId Empty => default;

    public bool IsEmpty => Value == Guid.Empty;

    public static GraphGroupId New() => new(Guid.NewGuid());

    public int CompareTo(GraphGroupId other) => Value.CompareTo(other.Value);

    public override string ToString() => Value.ToString("D");

    internal static GraphGroupId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphGroupId id)
    {
        bool parsed = Guid.TryParse(value, out var guid);
        id = new GraphGroupId(guid);
        return parsed;
    }
}
