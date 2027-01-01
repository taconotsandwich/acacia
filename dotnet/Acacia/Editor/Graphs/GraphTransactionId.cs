namespace Acacia.Editor.Graphs;

/// <summary>Identity of one edit to a graph document.</summary>
public readonly record struct GraphTransactionId(Guid Value) : IComparable<GraphTransactionId>
{
    public static GraphTransactionId Empty => default;

    public bool IsEmpty => Value == Guid.Empty;

    public static GraphTransactionId New() => new(Guid.NewGuid());

    public int CompareTo(GraphTransactionId other) => Value.CompareTo(other.Value);

    public override string ToString() => Value.ToString("D");

    internal static GraphTransactionId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphTransactionId id)
    {
        bool parsed = Guid.TryParse(value, out var guid);
        id = new GraphTransactionId(guid);
        return parsed;
    }
}
