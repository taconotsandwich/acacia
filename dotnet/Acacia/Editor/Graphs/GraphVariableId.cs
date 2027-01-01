namespace Acacia.Editor.Graphs;

/// <summary>Identity of one graph variable.</summary>
public readonly record struct GraphVariableId(Guid Value) : IComparable<GraphVariableId>
{
    public static GraphVariableId Empty => default;

    public bool IsEmpty => Value == Guid.Empty;

    public static GraphVariableId New() => new(Guid.NewGuid());

    public int CompareTo(GraphVariableId other) => Value.CompareTo(other.Value);

    public override string ToString() => Value.ToString("D");

    internal static GraphVariableId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphVariableId id)
    {
        bool parsed = Guid.TryParse(value, out var guid);
        id = new GraphVariableId(guid);
        return parsed;
    }
}
