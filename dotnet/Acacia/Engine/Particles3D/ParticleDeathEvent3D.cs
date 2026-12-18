using System.Numerics;

namespace Acacia.Engine.Particles3D;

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
