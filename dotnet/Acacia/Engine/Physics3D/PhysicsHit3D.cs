using System.Numerics;

namespace Acacia.Engine.Physics3D;

/// <summary>Result for 3D raycasts and shape casts.</summary>
public readonly struct PhysicsHit3D
{
    public Entity Entity { get; }
    public Node? Node { get; }
    public Collider3D? Collider3D { get; }
    public Rigidbody3D? Rigidbody3D { get; }

    /// <summary>The point on the hit collider: where the shapes touch for a shape cast, where the ray
    /// enters for a raycast.</summary>
    public Vector3 Point { get; }

    public Vector3 Normal { get; }
    public float Distance { get; }

    internal PhysicsHit3D(Vector3 point, Vector3 normal, float distance, Entity entity)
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
