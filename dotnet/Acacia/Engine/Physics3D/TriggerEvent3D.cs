using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Describes a trigger volume overlap between two entities.</summary>
public readonly struct TriggerEvent3D
{
    public Node Receiver { get; }

    public Node? Other { get; }

    public Collider3D? ReceiverCollider { get; }

    public Collider3D? OtherCollider { get; }

    /// <summary>The phase of the trigger event.</summary>
    public PhysicsEventPhase Phase { get; }

    internal TriggerEvent3D(Node receiver, Node? other, PhysicsEventPhase phase)
    {
        Receiver = receiver;
        Other = other;
        ReceiverCollider = receiver.Get<Collider3D>();
        OtherCollider = other?.Get<Collider3D>();
        Phase = phase;
    }
}
#endif
