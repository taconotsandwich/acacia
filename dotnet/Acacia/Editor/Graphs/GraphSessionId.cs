namespace Acacia.Editor.Graphs;

/// <summary>Identity of one open graph session.</summary>
public readonly record struct GraphSessionId(Guid Value) : IComparable<GraphSessionId>
{
    public static GraphSessionId Empty => default;

    public bool IsEmpty => Value == Guid.Empty;

    public static GraphSessionId New() => new(Guid.NewGuid());

    public int CompareTo(GraphSessionId other) => Value.CompareTo(other.Value);

    public override string ToString() => Value.ToString("D");

    internal static GraphSessionId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphSessionId id)
    {
        bool parsed = Guid.TryParse(value, out var guid);
        id = new GraphSessionId(guid);
        return parsed;
    }
}
