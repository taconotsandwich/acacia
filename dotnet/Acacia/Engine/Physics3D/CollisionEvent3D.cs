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

    /// <summary>
    /// The linear velocity of the other node's body minus the receiver's, as the physics step that reported the
    /// collision began: how fast the other node moves as seen from the receiver. A node without a body counts as
    /// still, and the exit of a pair whose body was removed carries zero.
    /// </summary>
    public Vector3 RelativeVelocity { get; }

    /// <summary>The total normal impulse applied to resolve the collision.</summary>
    public float TotalNormalImpulse { get; }

    /// <summary>
    /// The total tangent impulse applied to resolve the collision, from the receiver's side: the other node
    /// receives its negation.
    /// </summary>
    public Vector3 TotalTangentImpulse { get; }

    /// <summary>The phase of the collision event.</summary>
    public PhysicsEventPhase Phase { get; }

    internal CollisionEvent3D(
        Node receiver,
        Node? other,
        ReadOnlyMemory<ContactPoint3D> contacts,
        float totalNormalImpulse,
        Vector3 totalTangentImpulse,
        Vector3 relativeVelocity,
        PhysicsEventPhase phase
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
        TotalTangentImpulse = totalTangentImpulse;
        Phase = phase;
    }
}
#endif
