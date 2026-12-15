namespace Acacia.Editor.Build;

public readonly record struct BuildProfileId(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public static BuildProfileId Empty => default;

    public override string ToString() => Value ?? string.Empty;
}
