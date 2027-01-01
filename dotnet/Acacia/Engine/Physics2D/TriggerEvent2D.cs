using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics2D;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
/// <summary>Describes a 2D trigger volume overlap between two entities.</summary>
public readonly struct TriggerEvent2D
{
    public Node Receiver { get; }

    public Node? Other { get; }

    public Collider2D? ReceiverCollider { get; }

    public Collider2D? OtherCollider { get; }

    /// <summary>The phase of the trigger event.</summary>
    public PhysicsEventPhase Phase { get; }

    internal TriggerEvent2D(Node receiver, Node? other, PhysicsEventPhase phase)
    {
        Receiver = receiver;
        Other = other;
        ReceiverCollider = receiver.Get<Collider2D>();
        OtherCollider = other?.Get<Collider2D>();
        Phase = phase;
    }
}
#endif
