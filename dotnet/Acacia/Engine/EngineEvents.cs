using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>The phase of a physics contact event.</summary>
public enum PhysicsEventPhase : byte
{
    /// <summary>The collision/trigger just started this frame.</summary>
    Enter = 0,
    /// <summary>The collision/trigger is ongoing from a previous frame.</summary>
    Stay = 1,
    /// <summary>The collision/trigger ended this frame.</summary>
    Exit = 2,
}

/// <summary>A single contact point from a collision.</summary>
public readonly struct ContactPoint
{
    /// <summary>The world-space position of the contact.</summary>
    public Vector3 Position { get; }
    /// <summary>The contact normal pointing from the reporting entity toward the other.</summary>
    public Vector3 Normal { get; }
    /// <summary>The penetration depth at this contact point.</summary>
    public float Penetration { get; }
    /// <summary>The impulse magnitude applied at this contact point.</summary>
    public float NormalImpulse { get; }

    public ContactPoint(Vector3 position, Vector3 normal, float penetration, float normalImpulse)
    {
        Position = position;
        Normal = normal;
        Penetration = penetration;
        NormalImpulse = normalImpulse;
    }
}

/// <summary>Describes a collision between two physics entities.</summary>
public readonly struct CollisionEvent
{
    public Node Self { get; }

    public Node? Other { get; }

    public Collider3D? SelfCollider { get; }

    public Collider3D? OtherCollider { get; }

    public Rigidbody3D? OtherRigidbody { get; }

    /// <summary>The contact points of the collision.</summary>
    public ReadOnlyMemory<ContactPoint> Contacts { get; }

    public Vector3 RelativeVelocity { get; }

    /// <summary>The total normal impulse applied to resolve the collision.</summary>
    public float TotalNormalImpulse { get; }

    /// <summary>The phase of the collision event.</summary>
    public PhysicsEventPhase Phase { get; }

    public CollisionEvent(
        Node self,
        Node? other,
        ReadOnlyMemory<ContactPoint> contacts,
        float totalNormalImpulse,
        PhysicsEventPhase phase,
        Vector3 relativeVelocity = default)
    {
        Self = self;
        Other = other;
        SelfCollider = self.Get<Collider3D>();
        OtherCollider = other?.Get<Collider3D>();
        OtherRigidbody = other?.Get<Rigidbody3D>();
        Contacts = contacts;
        RelativeVelocity = relativeVelocity;
        TotalNormalImpulse = totalNormalImpulse;
        Phase = phase;
    }
}

/// <summary>Describes a trigger volume overlap between two entities.</summary>
public readonly struct TriggerEvent
{
    public Node Self { get; }

    public Node? Other { get; }

    public Collider3D? SelfCollider { get; }

    public Collider3D? OtherCollider { get; }

    /// <summary>The phase of the trigger event.</summary>
    public PhysicsEventPhase Phase { get; }

    public TriggerEvent(Node self, Node? other, PhysicsEventPhase phase)
    {
        Self = self;
        Other = other;
        SelfCollider = self.Get<Collider3D>();
        OtherCollider = other?.Get<Collider3D>();
        Phase = phase;
    }
}
#endif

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
