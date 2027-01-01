namespace Acacia.Editor.Graphs;

/// <summary>Identity of one port in a graph document.</summary>
public readonly record struct GraphPortId(Guid Value) : IComparable<GraphPortId>
{
    public static GraphPortId Empty => default;

    public bool IsEmpty => Value == Guid.Empty;

    public static GraphPortId New() => new(Guid.NewGuid());

    public int CompareTo(GraphPortId other) => Value.CompareTo(other.Value);

    public override string ToString() => Value.ToString("D");

    internal static GraphPortId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphPortId id)
    {
        bool parsed = Guid.TryParse(value, out var guid);
        id = new GraphPortId(guid);
        return parsed;
    }
}
