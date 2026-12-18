using System.Numerics;

namespace Acacia.Engine.Particles2D;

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
