using System.Numerics;

namespace Acacia.Engine;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>Rule used to combine friction or restitution between two colliding physics materials.</summary>
public enum CombineMode : byte
{
    Average = 0,
    Minimum = 1,
    Maximum = 2,
    Multiply = 3,
}

/// <summary>The phase of a physics contact or trigger event.</summary>
public enum PhysicsEventPhase : byte
{
    /// <summary>The collision/trigger just started this frame.</summary>
    Enter = 0,
    /// <summary>The collision/trigger is ongoing from a previous frame.</summary>
    Stay = 1,
    /// <summary>The collision/trigger ended this frame.</summary>
    Exit = 2,
}
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>A single contact point from a collision.</summary>
public readonly struct ContactPoint3D
{
    /// <summary>The world-space position of the contact.</summary>
    public Vector3 Position { get; }
    /// <summary>The contact normal pointing from the reporting entity toward the other.</summary>
    public Vector3 Normal { get; }
    /// <summary>The penetration depth at this contact point.</summary>
    public float Penetration { get; }
    /// <summary>The impulse magnitude applied at this contact point.</summary>
    public float NormalImpulse { get; }

    public ContactPoint3D(Vector3 position, Vector3 normal, float penetration, float normalImpulse)
    {
        Position = position;
        Normal = normal;
        Penetration = penetration;
        NormalImpulse = normalImpulse;
    }
}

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
        Vector3 relativeVelocity = default)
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

/// <summary>Describes a trigger volume overlap between two entities.</summary>
public readonly struct TriggerEvent3D
{
    public Node Receiver { get; }

    public Node? Other { get; }

    public Collider3D? ReceiverCollider { get; }

    public Collider3D? OtherCollider { get; }

    /// <summary>The phase of the trigger event.</summary>
    public PhysicsEventPhase Phase { get; }

    public TriggerEvent3D(Node receiver, Node? other, PhysicsEventPhase phase)
    {
        Receiver = receiver;
        Other = other;
        ReceiverCollider = receiver.Get<Collider3D>();
        OtherCollider = other?.Get<Collider3D>();
        Phase = phase;
    }
}

/// <summary>Describes a 3D joint that exceeded its break force or torque threshold.</summary>
public readonly struct JointBrokenEvent3D
{
    public Node? Joint { get; }

    public Node? BodyA { get; }

    public Node? BodyB { get; }

    public float BreakingForce { get; }

    public float BreakingTorque { get; }

    public JointBrokenEvent3D(
        Node? joint,
        Node? bodyA,
        Node? bodyB,
        float breakingForce,
        float breakingTorque)
    {
        Joint = joint;
        BodyA = bodyA;
        BodyB = bodyB;
        BreakingForce = breakingForce;
        BreakingTorque = breakingTorque;
    }
}
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
/// <summary>A single 2D contact point from a collision.</summary>
public readonly struct ContactPoint2D
{
    /// <summary>The world-space position of the contact.</summary>
    public Vector2 Position { get; }
    /// <summary>The contact normal pointing from the reporting entity toward the other.</summary>
    public Vector2 Normal { get; }
    /// <summary>The penetration depth at this contact point.</summary>
    public float Penetration { get; }
    /// <summary>The impulse magnitude applied at this contact point.</summary>
    public float NormalImpulse { get; }

    public ContactPoint2D(Vector2 position, Vector2 normal, float penetration, float normalImpulse)
    {
        Position = position;
        Normal = normal;
        Penetration = penetration;
        NormalImpulse = normalImpulse;
    }
}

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

    /// <summary>The total normal impulse applied to resolve the collision.</summary>
    public float TotalNormalImpulse { get; }

    /// <summary>The total tangent impulse applied to resolve the collision.</summary>
    public float TotalTangentImpulse { get; }

    /// <summary>The phase of the collision event.</summary>
    public PhysicsEventPhase Phase { get; }

    public CollisionEvent2D(
        Node receiver,
        Node? other,
        ReadOnlyMemory<ContactPoint2D> contacts,
        float totalNormalImpulse,
        float totalTangentImpulse,
        PhysicsEventPhase phase)
    {
        Receiver = receiver;
        Other = other;
        ReceiverCollider = receiver.Get<Collider2D>();
        OtherCollider = other?.Get<Collider2D>();
        OtherRigidbody = other?.Get<Rigidbody2D>();
        Contacts = contacts;
        TotalNormalImpulse = totalNormalImpulse;
        TotalTangentImpulse = totalTangentImpulse;
        Phase = phase;
    }
}

/// <summary>Describes a 2D trigger volume overlap between two entities.</summary>
public readonly struct TriggerEvent2D
{
    public Node Receiver { get; }

    public Node? Other { get; }

    public Collider2D? ReceiverCollider { get; }

    public Collider2D? OtherCollider { get; }

    /// <summary>The phase of the trigger event.</summary>
    public PhysicsEventPhase Phase { get; }

    public TriggerEvent2D(Node receiver, Node? other, PhysicsEventPhase phase)
    {
        Receiver = receiver;
        Other = other;
        ReceiverCollider = receiver.Get<Collider2D>();
        OtherCollider = other?.Get<Collider2D>();
        Phase = phase;
    }
}

/// <summary>Describes a 2D joint that exceeded its break force or torque threshold.</summary>
public readonly struct JointBrokenEvent2D
{
    public Node? Joint { get; }

    public Node? BodyA { get; }

    public Node? BodyB { get; }

    public float BreakingForce { get; }

    public float BreakingTorque { get; }

    public JointBrokenEvent2D(
        Node? joint,
        Node? bodyA,
        Node? bodyB,
        float breakingForce,
        float breakingTorque)
    {
        Joint = joint;
        BodyA = bodyA;
        BodyB = bodyB;
        BreakingForce = breakingForce;
        BreakingTorque = breakingTorque;
    }
}
#endif

/// <summary>Raised when the application exit has been requested.</summary>
public readonly struct ApplicationQuitEvent;

/// <summary>Raised when the application gains or loses input focus.</summary>
public readonly record struct ApplicationFocusEvent(bool Focused);

/// <summary>Raised after a node has been fully loaded.</summary>
public readonly struct NodeLoadedEvent
{
    /// <summary>The name of the node that was loaded.</summary>
    public string NodeName { get; }

    public NodeLoadedEvent(string nodeName)
    {
        NodeName = nodeName;
    }
}
