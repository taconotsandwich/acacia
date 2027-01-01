namespace Acacia.Editor.Graphs;

/// <summary>Identity of one graph document.</summary>
public readonly record struct GraphId(Guid Value) : IComparable<GraphId>
{
    public static GraphId Empty => default;

    public bool IsEmpty => Value == Guid.Empty;

    public static GraphId New() => new(Guid.NewGuid());

    public int CompareTo(GraphId other) => Value.CompareTo(other.Value);

    public override string ToString() => Value.ToString("D");

    internal static GraphId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphId id)
    {
        bool parsed = Guid.TryParse(value, out var guid);
        id = new GraphId(guid);
        return parsed;
    }
}
