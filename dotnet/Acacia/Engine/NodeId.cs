namespace Acacia.Engine;

/// <summary>Stable identity for a live node instance.</summary>
public readonly record struct NodeId(Guid Value)
{
    public override string ToString() => Value.ToString();
}
