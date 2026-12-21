namespace Acacia.Editor.Graphs;

public readonly record struct NoteId : IComparable<NoteId>
{
    private readonly Guid _value;

    private NoteId(Guid value)
    {
        _value = value;
    }

    public static readonly NoteId Nil = new(Guid.Empty);

    public static NoteId New() => new(Guid.NewGuid());

    public static NoteId FromUuid(Guid value) => new(value);

    public Guid Value => _value;

    public bool IsNil => _value == Guid.Empty;

    public int CompareTo(NoteId other) => _value.CompareTo(other._value);

    public override string ToString() => _value.ToString("D");

    internal static NoteId Parse(string value) => new(Guid.Parse(value));

    internal static bool TryParse(string? value, out NoteId id)
    {
        if (Guid.TryParse(value, out var parsed))
        {
            id = new NoteId(parsed);
            return true;
        }

        id = Nil;
        return false;
    }
}
