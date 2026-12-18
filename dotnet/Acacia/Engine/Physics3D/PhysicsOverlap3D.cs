namespace Acacia.Engine.Physics3D;

/// <summary>Result for 3D overlap queries.</summary>
public readonly struct PhysicsOverlap3D
{
    public EntityRef Entity { get; }
    public Node? Node { get; }
    public Collider3D? Collider3D { get; }
    public Rigidbody3D? Rigidbody3D { get; }

    internal PhysicsOverlap3D(EntityRef entity)
    {
        Entity = entity;
        Node = entity.Node;
        Collider3D = Node?.Get<Collider3D>();
        Rigidbody3D = Node?.Get<Rigidbody3D>();
    }
}
