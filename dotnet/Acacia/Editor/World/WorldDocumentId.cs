namespace Acacia.Editor.World;

public readonly record struct WorldDocumentId(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public static WorldDocumentId Empty => default;

    public override string ToString() => Value ?? string.Empty;
}
