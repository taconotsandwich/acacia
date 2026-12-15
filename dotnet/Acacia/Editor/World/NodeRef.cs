namespace Acacia.Editor.World;

public readonly record struct NodeRef(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public static NodeRef Empty => default;

    public override string ToString() => Value ?? string.Empty;
}
