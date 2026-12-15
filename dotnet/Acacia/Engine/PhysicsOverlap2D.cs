#nullable enable

namespace Acacia.Engine;

/// <summary>Result of a 2D overlap or point-inside query.</summary>
public readonly struct PhysicsOverlap2D
{
    public EntityRef Entity { get; }
    public Node? Node { get; }

    internal PhysicsOverlap2D(EntityRef entity)
    {
        Entity = entity;
        Node = entity.Node;
    }
}
