using System.Numerics;

namespace Acacia.Engine.Particles3D;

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
