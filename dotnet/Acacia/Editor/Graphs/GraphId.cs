namespace Acacia.Editor.Graphs;

public readonly record struct GraphId : IComparable<GraphId>
{
    private readonly Guid _value;

    private GraphId(Guid value)
    {
        _value = value;
    }

    public static readonly GraphId Nil = new(Guid.Empty);

    public static GraphId New() => new(Guid.NewGuid());

    public static GraphId FromUuid(Guid value) => new(value);

    public Guid Value => _value;

    public bool IsNil => _value == Guid.Empty;

    public int CompareTo(GraphId other) => _value.CompareTo(other._value);

    public override string ToString() => _value.ToString("D");

    internal static GraphId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GraphId id)
    {
        if (Guid.TryParse(value, out var parsed))
        {
            id = new GraphId(parsed);
            return true;
        }

        id = Nil;
        return false;
    }
}
