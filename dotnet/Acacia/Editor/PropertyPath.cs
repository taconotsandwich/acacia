namespace Acacia.Editor;

/// <summary>Stable property path inside a component or settings object.</summary>
public readonly record struct PropertyPath
{
    private readonly string? _value;

    public PropertyPath(string value) => _value = string.IsNullOrWhiteSpace(value) ? null : value;

    public string Value => _value ?? string.Empty;

    /// <summary>Whether this names nothing, as <c>default</c> and any blank text do.</summary>
    public bool IsEmpty => _value is null;

    public override string ToString() => Value;
}
