namespace Acacia.Editor;

/// <summary>Stable property path inside a component or settings object.</summary>
public readonly record struct PropertyPath(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public static PropertyPath Empty => default;

    public override string ToString() => Value ?? string.Empty;
}
