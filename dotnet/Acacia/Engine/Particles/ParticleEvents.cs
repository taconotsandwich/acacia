using System.Numerics;

namespace Acacia.Engine.Particles;

// Particle events reach scripts through Events (implement IHandle<T> or read
// Events.Read<T>()) one frame after the simulation raised them. Death and
// collision events come from CPU-backend systems whose effect asks for them
// in its `events` table; every system reports when it finishes. 3D systems
// raise the *3D types, 2D systems the *2D types.

/// <summary>A particle of a 3D system reached the end of its lifetime.</summary>
public readonly struct ParticleDeathEvent3D
{
    /// <summary>The node of the system the particle belonged to, if it still exists.</summary>
    public Node? Emitter { get; }

    /// <summary>World-space position of the particle at death.</summary>
    public Vector3 Position { get; }

    /// <summary>World-space velocity of the particle at death.</summary>
    public Vector3 Velocity { get; }

    /// <summary>The particle's total lifetime in seconds.</summary>
    public float Lifetime { get; }

    /// <summary>Create a death event.</summary>
    public ParticleDeathEvent3D(Node? emitter, Vector3 position, Vector3 velocity, float lifetime)
    {
        Emitter = emitter;
        Position = position;
        Velocity = velocity;
        Lifetime = lifetime;
    }
}

/// <summary>A particle of a 2D system reached the end of its lifetime.</summary>
public readonly struct ParticleDeathEvent2D
{
    /// <summary>The node of the system the particle belonged to, if it still exists.</summary>
    public Node? Emitter { get; }

    /// <summary>World-space position of the particle at death.</summary>
    public Vector2 Position { get; }

    /// <summary>World-space velocity of the particle at death.</summary>
    public Vector2 Velocity { get; }

    /// <summary>The particle's total lifetime in seconds.</summary>
    public float Lifetime { get; }

    /// <summary>Create a death event.</summary>
    public ParticleDeathEvent2D(Node? emitter, Vector2 position, Vector2 velocity, float lifetime)
    {
        Emitter = emitter;
        Position = position;
        Velocity = velocity;
        Lifetime = lifetime;
    }
}

/// <summary>A particle of a 3D system hit a physics collider.</summary>
public readonly struct ParticleCollisionEvent3D
{
    /// <summary>The node of the system the particle belonged to, if it still exists.</summary>
    public Node? Emitter { get; }

    /// <summary>World-space contact point.</summary>
    public Vector3 Position { get; }

    /// <summary>World-space surface normal at the contact point.</summary>
    public Vector3 Normal { get; }

    /// <summary>The node the particle hit, if it still exists.</summary>
    public Node? CollidedNode { get; }

    /// <summary>Create a collision event.</summary>
    public ParticleCollisionEvent3D(Node? emitter, Vector3 position, Vector3 normal, Node? collidedNode)
    {
        Emitter = emitter;
        Position = position;
        Normal = normal;
        CollidedNode = collidedNode;
    }
}

/// <summary>A particle of a 2D system hit a physics collider.</summary>
public readonly struct ParticleCollisionEvent2D
{
    /// <summary>The node of the system the particle belonged to, if it still exists.</summary>
    public Node? Emitter { get; }

    /// <summary>World-space contact point.</summary>
    public Vector2 Position { get; }

    /// <summary>World-space surface normal at the contact point.</summary>
    public Vector2 Normal { get; }

    /// <summary>The node the particle hit, if it still exists.</summary>
    public Node? CollidedNode { get; }

    /// <summary>Create a collision event.</summary>
    public ParticleCollisionEvent2D(Node? emitter, Vector2 position, Vector2 normal, Node? collidedNode)
    {
        Emitter = emitter;
        Position = position;
        Normal = normal;
        CollidedNode = collidedNode;
    }
}

/// <summary>
/// A 3D particle system finished: its emission ended (or it was stopped
/// gracefully) and its last particle died.
/// </summary>
public readonly struct ParticleSystemFinishedEvent3D
{
    /// <summary>The node of the system that finished, if it still exists.</summary>
    public Node? Emitter { get; }

    /// <summary>Create a finished event.</summary>
    public ParticleSystemFinishedEvent3D(Node? emitter) => Emitter = emitter;
}

/// <summary>
/// A 2D particle system finished: its emission ended (or it was stopped
/// gracefully) and its last particle died.
/// </summary>
public readonly struct ParticleSystemFinishedEvent2D
{
    /// <summary>The node of the system that finished, if it still exists.</summary>
    public Node? Emitter { get; }

    /// <summary>Create a finished event.</summary>
    public ParticleSystemFinishedEvent2D(Node? emitter) => Emitter = emitter;
}
