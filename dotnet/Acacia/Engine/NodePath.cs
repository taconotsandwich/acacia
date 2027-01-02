namespace Acacia.Engine;

/// <summary>Typed path through the live node hierarchy.</summary>
public readonly record struct NodePath
{
    internal const string SelfSegment = ".";

    private readonly string? _value;

    public NodePath(string value)
    {
        RuntimeReferenceGuards.RequirePathText(value, nameof(value));
        _value = value;
    }

    /// <summary>The path text. An unset path is <see cref="This"/>.</summary>
    public string Value => _value ?? SelfSegment;

    /// <summary>The node the path starts from.</summary>
    public static NodePath This => default;

    public bool IsSelf => string.Equals(Value, SelfSegment, StringComparison.Ordinal);

    public bool Equals(NodePath other) => string.Equals(Value, other.Value, StringComparison.Ordinal);

    public override int GetHashCode() => StringComparer.Ordinal.GetHashCode(Value);

    public override string ToString() => Value;
}
