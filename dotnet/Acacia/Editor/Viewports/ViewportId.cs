namespace Acacia.Editor.Viewports;

/// <summary>Names a viewport.</summary>
public readonly record struct ViewportId
{
    private readonly string? _value;

    public ViewportId(string value) => _value = string.IsNullOrWhiteSpace(value) ? null : value;

    public string Value => _value ?? string.Empty;

    /// <summary>Whether this names nothing, as <c>default</c> and any blank text do.</summary>
    public bool IsEmpty => _value is null;

    public override string ToString() => Value;
}
