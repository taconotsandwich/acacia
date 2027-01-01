using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics2D;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
/// <summary>Describes a 2D collision between two physics entities.</summary>
public readonly struct CollisionEvent2D
{
    public Node Receiver { get; }

    public Node? Other { get; }

    public Collider2D? ReceiverCollider { get; }

    public Collider2D? OtherCollider { get; }

    public Rigidbody2D? OtherRigidbody { get; }

    /// <summary>The contact points of the collision.</summary>
    public ReadOnlyMemory<ContactPoint2D> Contacts { get; }

    /// <summary>
    /// The linear velocity of the other node's body minus the receiver's, as the physics step that reported the
    /// collision began: how fast the other node moves as seen from the receiver. A node without a body counts as
    /// still, and the exit of a pair whose body was removed carries zero.
    /// </summary>
    public Vector2 RelativeVelocity { get; }

    /// <summary>The total normal impulse applied to resolve the collision.</summary>
    public float TotalNormalImpulse { get; }

    /// <summary>
    /// The total tangent impulse applied to resolve the collision, from the receiver's side: the other node
    /// receives its negation.
    /// </summary>
    public float TotalTangentImpulse { get; }

    /// <summary>The phase of the collision event.</summary>
    public PhysicsEventPhase Phase { get; }

    internal CollisionEvent2D(
        Node receiver,
        Node? other,
        ReadOnlyMemory<ContactPoint2D> contacts,
        float totalNormalImpulse,
        float totalTangentImpulse,
        Vector2 relativeVelocity,
        PhysicsEventPhase phase
    )
    {
        Receiver = receiver;
        Other = other;
        ReceiverCollider = receiver.Get<Collider2D>();
        OtherCollider = other?.Get<Collider2D>();
        OtherRigidbody = other?.Get<Rigidbody2D>();
        Contacts = contacts;
        RelativeVelocity = relativeVelocity;
        TotalNormalImpulse = totalNormalImpulse;
        TotalTangentImpulse = totalTangentImpulse;
        Phase = phase;
    }
}
#endif
