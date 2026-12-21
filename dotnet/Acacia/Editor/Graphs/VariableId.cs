namespace Acacia.Editor.Graphs;

public readonly record struct VariableId : IComparable<VariableId>
{
    private readonly Guid _value;

    private VariableId(Guid value)
    {
        _value = value;
    }

    public static readonly VariableId Nil = new(Guid.Empty);

    public static VariableId New() => new(Guid.NewGuid());

    public static VariableId FromUuid(Guid value) => new(value);

    public Guid Value => _value;

    public bool IsNil => _value == Guid.Empty;

    public int CompareTo(VariableId other) => _value.CompareTo(other._value);

    public override string ToString() => _value.ToString("D");

    internal static VariableId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out VariableId id)
    {
        if (Guid.TryParse(value, out var parsed))
        {
            id = new VariableId(parsed);
            return true;
        }

        id = Nil;
        return false;
    }
}
