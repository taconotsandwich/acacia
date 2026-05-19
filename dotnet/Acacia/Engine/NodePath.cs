namespace Acacia.Engine;

/// <summary>Typed path through the live node hierarchy.</summary>
public readonly record struct NodePath(string Value)
{
    public override string ToString() => Value;
}
