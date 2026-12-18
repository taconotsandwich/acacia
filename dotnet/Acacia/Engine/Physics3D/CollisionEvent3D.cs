#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

/// <summary>Describes a collision between two physics entities.</summary>
public readonly struct CollisionEvent3D
{
    public Node Receiver { get; }

    public Node? Other { get; }

    public Collider3D? ReceiverCollider { get; }

    public Collider3D? OtherCollider { get; }

    public Rigidbody3D? OtherRigidbody { get; }

    /// <summary>The contact points of the collision.</summary>
    public ReadOnlyMemory<ContactPoint3D> Contacts { get; }

    public Vector3 RelativeVelocity { get; }

    /// <summary>The total normal impulse applied to resolve the collision.</summary>
    public float TotalNormalImpulse { get; }

    /// <summary>The phase of the collision event.</summary>
    public PhysicsEventPhase Phase { get; }

    public CollisionEvent3D(
        Node receiver,
        Node? other,
        ReadOnlyMemory<ContactPoint3D> contacts,
        float totalNormalImpulse,
        PhysicsEventPhase phase,
        Vector3 relativeVelocity = default
    )
    {
        Receiver = receiver;
        Other = other;
        ReceiverCollider = receiver.Get<Collider3D>();
        OtherCollider = other?.Get<Collider3D>();
        OtherRigidbody = other?.Get<Rigidbody3D>();
        Contacts = contacts;
        RelativeVelocity = relativeVelocity;
        TotalNormalImpulse = totalNormalImpulse;
        Phase = phase;
    }
}
#endif
