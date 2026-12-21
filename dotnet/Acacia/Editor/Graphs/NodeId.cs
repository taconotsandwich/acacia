namespace Acacia.Editor.Graphs;

public readonly record struct NodeId : IComparable<NodeId>
{
    private readonly Guid _value;

    private NodeId(Guid value)
    {
        _value = value;
    }

    public static readonly NodeId Nil = new(Guid.Empty);

    public static NodeId New() => new(Guid.NewGuid());

    public static NodeId FromUuid(Guid value) => new(value);

    public Guid Value => _value;

    public bool IsNil => _value == Guid.Empty;

    public int CompareTo(NodeId other) => _value.CompareTo(other._value);

    public override string ToString() => _value.ToString("D");

    internal static NodeId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out NodeId id)
    {
        if (Guid.TryParse(value, out var parsed))
        {
            id = new NodeId(parsed);
            return true;
        }

        id = Nil;
        return false;
    }
}
