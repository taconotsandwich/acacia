namespace Acacia.Editor.Build;

/// <summary>Names a build profile.</summary>
public readonly record struct BuildProfileId
{
    private readonly string? _value;

    public BuildProfileId(string value) => _value = string.IsNullOrWhiteSpace(value) ? null : value;

    public string Value => _value ?? string.Empty;

    /// <summary>Whether this names nothing, as <c>default</c> and any blank text do.</summary>
    public bool IsEmpty => _value is null;

    public override string ToString() => Value;
}
