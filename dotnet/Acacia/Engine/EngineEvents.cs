using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
/// <summary>The phase of a 3D physics contact event.</summary>
public enum PhysicsEventPhase3D : byte
{
    /// <summary>The collision/trigger just started this frame.</summary>
    Enter = 0,
    /// <summary>The collision/trigger is ongoing from a previous frame.</summary>
    Stay = 1,
    /// <summary>The collision/trigger ended this frame.</summary>
    Exit = 2,
}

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
    public Node Self { get; }

    public Node? Other { get; }

    public Collider3D? SelfCollider { get; }

    public Collider3D? OtherCollider { get; }

    public Rigidbody3D? OtherRigidbody { get; }

    /// <summary>The contact points of the collision.</summary>
    public ReadOnlyMemory<ContactPoint3D> Contacts { get; }

    public Vector3 RelativeVelocity { get; }

    /// <summary>The total normal impulse applied to resolve the collision.</summary>
    public float TotalNormalImpulse { get; }

    /// <summary>The phase of the collision event.</summary>
    public PhysicsEventPhase3D Phase { get; }

    public CollisionEvent3D(
        Node self,
        Node? other,
        ReadOnlyMemory<ContactPoint3D> contacts,
        float totalNormalImpulse,
        PhysicsEventPhase3D phase,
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
public readonly struct TriggerEvent3D
{
    public Node Self { get; }

    public Node? Other { get; }

    public Collider3D? SelfCollider { get; }

    public Collider3D? OtherCollider { get; }

    /// <summary>The phase of the trigger event.</summary>
    public PhysicsEventPhase3D Phase { get; }

    public TriggerEvent3D(Node self, Node? other, PhysicsEventPhase3D phase)
    {
        Self = self;
        Other = other;
        SelfCollider = self.Get<Collider3D>();
        OtherCollider = other?.Get<Collider3D>();
        Phase = phase;
    }
}
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
/// <summary>The phase of a 2D physics contact event.</summary>
public enum PhysicsEventPhase2D : byte
{
    /// <summary>The collision/trigger just started this frame.</summary>
    Enter = 0,
    /// <summary>The collision/trigger is ongoing from a previous frame.</summary>
    Stay = 1,
    /// <summary>The collision/trigger ended this frame.</summary>
    Exit = 2,
}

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
    public Node Self { get; }

    public Node? Other { get; }

    public Collider2D? SelfCollider { get; }

    public Collider2D? OtherCollider { get; }

    public Rigidbody2D? OtherRigidbody { get; }

    /// <summary>The contact points of the collision.</summary>
    public ReadOnlyMemory<ContactPoint2D> Contacts { get; }

    /// <summary>The total normal impulse applied to resolve the collision.</summary>
    public float TotalNormalImpulse { get; }

    /// <summary>The total tangent impulse applied to resolve the collision.</summary>
    public float TotalTangentImpulse { get; }

    /// <summary>The phase of the collision event.</summary>
    public PhysicsEventPhase2D Phase { get; }

    public CollisionEvent2D(
        Node self,
        Node? other,
        ReadOnlyMemory<ContactPoint2D> contacts,
        float totalNormalImpulse,
        float totalTangentImpulse,
        PhysicsEventPhase2D phase)
    {
        Self = self;
        Other = other;
        SelfCollider = self.Get<Collider2D>();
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
    public Node Self { get; }

    public Node? Other { get; }

    public Collider2D? SelfCollider { get; }

    public Collider2D? OtherCollider { get; }

    /// <summary>The phase of the trigger event.</summary>
    public PhysicsEventPhase2D Phase { get; }

    public TriggerEvent2D(Node self, Node? other, PhysicsEventPhase2D phase)
    {
        Self = self;
        Other = other;
        SelfCollider = self.Get<Collider2D>();
        OtherCollider = other?.Get<Collider2D>();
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
