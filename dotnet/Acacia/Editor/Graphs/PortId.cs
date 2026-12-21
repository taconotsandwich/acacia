namespace Acacia.Editor.Graphs;

public readonly record struct PortId : IComparable<PortId>
{
    private readonly Guid _value;

    private PortId(Guid value)
    {
        _value = value;
    }

    public static readonly PortId Nil = new(Guid.Empty);

    public static PortId New() => new(Guid.NewGuid());

    public static PortId FromUuid(Guid value) => new(value);

    public Guid Value => _value;

    public bool IsNil => _value == Guid.Empty;

    public int CompareTo(PortId other) => _value.CompareTo(other._value);

    public override string ToString() => _value.ToString("D");

    internal static PortId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out PortId id)
    {
        if (Guid.TryParse(value, out var parsed))
        {
            id = new PortId(parsed);
            return true;
        }

        id = Nil;
        return false;
    }
}
