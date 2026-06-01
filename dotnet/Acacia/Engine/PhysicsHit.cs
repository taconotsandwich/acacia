using System.Numerics;

namespace Acacia.Engine;

/// <summary>Unified result for raycasts and shape casts.</summary>
public readonly struct PhysicsHit
{
    public EntityRef Entity { get; }
    public Node? Node { get; }
    public Collider3D? Collider3D { get; }
    public Rigidbody3D? Rigidbody3D { get; }
    public Vector3 Point { get; }
    public Vector3 Normal { get; }
    public float Distance { get; }

    internal PhysicsHit(Vector3 point, Vector3 normal, float distance, EntityRef entity)
    {
        Entity = entity;
        Node = entity.Node;
        Collider3D = Node?.Get<Collider3D>();
        Rigidbody3D = Node?.Get<Rigidbody3D>();
        Point = point;
        Normal = normal;
        Distance = distance;
    }
}

/// <summary>Result for overlap queries.</summary>
public readonly struct PhysicsOverlap
{
    public EntityRef Entity { get; }
    public Node? Node { get; }
    public Collider3D? Collider3D { get; }
    public Rigidbody3D? Rigidbody3D { get; }

    internal PhysicsOverlap(EntityRef entity)
    {
        Entity = entity;
        Node = entity.Node;
        Collider3D = Node?.Get<Collider3D>();
        Rigidbody3D = Node?.Get<Rigidbody3D>();
    }
}
