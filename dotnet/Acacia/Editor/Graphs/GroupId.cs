namespace Acacia.Editor.Graphs;

public readonly record struct GroupId : IComparable<GroupId>
{
    private readonly Guid _value;

    private GroupId(Guid value)
    {
        _value = value;
    }

    public static readonly GroupId Nil = new(Guid.Empty);

    public static GroupId New() => new(Guid.NewGuid());

    public static GroupId FromUuid(Guid value) => new(value);

    public Guid Value => _value;

    public bool IsNil => _value == Guid.Empty;

    public int CompareTo(GroupId other) => _value.CompareTo(other._value);

    public override string ToString() => _value.ToString("D");

    internal static GroupId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out GroupId id)
    {
        if (Guid.TryParse(value, out var parsed))
        {
            id = new GroupId(parsed);
            return true;
        }

        id = Nil;
        return false;
    }
}
