namespace Acacia.Editor.Graphs;

public readonly record struct EdgeId : IComparable<EdgeId>
{
    private readonly Guid _value;

    private EdgeId(Guid value)
    {
        _value = value;
    }

    public static readonly EdgeId Nil = new(Guid.Empty);

    public static EdgeId New() => new(Guid.NewGuid());

    public static EdgeId FromUuid(Guid value) => new(value);

    public Guid Value => _value;

    public bool IsNil => _value == Guid.Empty;

    public int CompareTo(EdgeId other) => _value.CompareTo(other._value);

    public override string ToString() => _value.ToString("D");

    internal static EdgeId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out EdgeId id)
    {
        if (Guid.TryParse(value, out var parsed))
        {
            id = new EdgeId(parsed);
            return true;
        }

        id = Nil;
        return false;
    }
}
