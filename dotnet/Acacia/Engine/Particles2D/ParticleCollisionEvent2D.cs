using System.Numerics;

namespace Acacia.Engine.Particles2D;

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
