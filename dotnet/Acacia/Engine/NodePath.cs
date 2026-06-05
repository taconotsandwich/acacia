namespace Acacia.Engine;

/// <summary>Typed path through the live node hierarchy.</summary>
public readonly record struct NodePath
{
    internal const string SelfSegment = ".";

    public NodePath(string value)
    {
        RuntimeReferenceGuards.RequirePathText(value, nameof(value));
        Value = value;
    }

    public string Value { get; }

    public static NodePath Self => new(SelfSegment);

    public bool IsSelf => string.Equals(Value, SelfSegment, StringComparison.Ordinal);

    public override string ToString() => Value ?? string.Empty;
}
