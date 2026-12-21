namespace Acacia.Editor.Graphs;

public readonly record struct GraphSessionId : IComparable<GraphSessionId>
{
    private readonly Guid _value;

    private GraphSessionId(Guid value)
    {
        _value = value;
    }

    public static readonly GraphSessionId Nil = new(Guid.Empty);

    public static GraphSessionId New() => new(Guid.NewGuid());

    public static GraphSessionId FromUuid(Guid value) => new(value);

    public Guid AsUuid() => _value;

    public bool IsNil => _value == Guid.Empty;

    public int CompareTo(GraphSessionId other) => _value.CompareTo(other._value);

    public override string ToString() => _value.ToString("D");

    internal static GraphSessionId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphSessionId id)
    {
        if (Guid.TryParse(value, out var parsed))
        {
            id = new GraphSessionId(parsed);
            return true;
        }

        id = Nil;
        return false;
    }
}
