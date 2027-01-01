namespace Acacia.Editor.World;

/// <summary>Names an open world document.</summary>
public readonly record struct WorldDocumentId
{
    private readonly string? _value;

    public WorldDocumentId(string value) => _value = string.IsNullOrWhiteSpace(value) ? null : value;

    public string Value => _value ?? string.Empty;

    /// <summary>Whether this names nothing, as <c>default</c> and any blank text do.</summary>
    public bool IsEmpty => _value is null;

    public override string ToString() => Value;
}
