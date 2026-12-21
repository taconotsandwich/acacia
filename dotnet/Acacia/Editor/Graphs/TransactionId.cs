namespace Acacia.Editor.Graphs;

public readonly record struct TransactionId : IComparable<TransactionId>
{
    private readonly Guid _value;

    private TransactionId(Guid value)
    {
        _value = value;
    }

    public static readonly TransactionId Nil = new(Guid.Empty);

    public static TransactionId New() => new(Guid.NewGuid());

    public static TransactionId FromUuid(Guid value) => new(value);

    public Guid Value => _value;

    public bool IsNil => _value == Guid.Empty;

    public int CompareTo(TransactionId other) => _value.CompareTo(other._value);

    public override string ToString() => _value.ToString("D");

    internal static TransactionId Parse(string value) => new(Guid.Parse(value));
}
