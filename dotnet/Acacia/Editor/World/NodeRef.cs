namespace Acacia.Editor.World;

/// <summary>A node of the open world, by its id.</summary>
public readonly record struct NodeRef
{
    private readonly string? _value;

    public NodeRef(string value) => _value = string.IsNullOrWhiteSpace(value) ? null : value;

    public string Value => _value ?? string.Empty;

    /// <summary>Whether this names nothing, as <c>default</c> and any blank text do.</summary>
    public bool IsEmpty => _value is null;

    public override string ToString() => Value;
}
