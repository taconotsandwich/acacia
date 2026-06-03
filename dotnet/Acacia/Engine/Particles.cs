using System.Numerics;

namespace Acacia.Engine;

/// <summary>Which simulation backend a <see cref="ParticleSystem3D"/> uses.</summary>
public enum ParticleBackend : byte
{
    /// <summary>Modifiers run in Rust on the CPU; the instance buffer is uploaded each frame.</summary>
    Cpu = 0,
    /// <summary>Spawn parameters are uploaded and compute passes are dispatched on the GPU.</summary>
    Gpu = 1,
}

/// <summary>How particles are turned into renderable geometry.</summary>
/// <remarks>
/// Named <c>ParticleRenderMode</c> (the particle spec section 13 calls it
/// <c>RenderMode</c>) to avoid colliding with the UI <see cref="RenderMode"/> in
/// the same namespace.
/// </remarks>
public enum ParticleRenderMode
{
    /// <summary>Camera-facing quad (the default).</summary>
    Billboard = 0,
    /// <summary>Quad stretched along the velocity direction.</summary>
    StretchedBillboard = 1,
    /// <summary>An instanced mesh per particle.</summary>
    Mesh = 2,
    /// <summary>A connected ribbon following each particle.</summary>
    Trail = 3,
}

/// <summary>How particles are sorted before drawing.</summary>
/// <remarks>Named <c>ParticleSortMode</c> for symmetry with <see cref="ParticleRenderMode"/>.</remarks>
public enum ParticleSortMode
{
    /// <summary>No sorting (cheapest; correct for additive blending).</summary>
    None = 0,
    /// <summary>Sort whole emitters against each other by distance.</summary>
    PerEmitter = 1,
    /// <summary>Sort individual particles back-to-front.</summary>
    PerParticle = 2,
}

/// <summary>
/// The backend-agnostic particle effect asset (<c>.acaciavfx</c>) referenced by
/// a <see cref="ParticleSystem3D"/>.
/// </summary>
/// <remarks>
/// Authored emitter behavior (spawn rate, speed/lifetime ranges, shape,
/// modifiers, render/sort mode, bursts) lives on this asset. Typed accessors for
/// the loaded effect data are not yet exposed over the FFI; this type currently
/// serves as the <see cref="AssetRef{T}"/> target for <see cref="ParticleSystem3D.Effect"/>.
/// </remarks>
public sealed class ParticleEffect : Asset
{
}

/// <summary>Emitted when a particle reaches the end of its lifetime and is removed.</summary>
/// <remarks>
/// Event delivery to managed scripts is not wired in this build; the type is
/// defined to match the particle spec section 13 surface.
/// </remarks>
public readonly struct ParticleDeathEvent
{
    /// <summary>World-space position of the particle at death.</summary>
    public Vector3 Position { get; }

    /// <summary>World-space velocity of the particle at death.</summary>
    public Vector3 Velocity { get; }

    /// <summary>The particle's total lifetime in seconds.</summary>
    public float Lifetime { get; }

    /// <summary>Create a death event with explicit final particle state.</summary>
    public ParticleDeathEvent(Vector3 position, Vector3 velocity, float lifetime)
    {
        Position = position;
        Velocity = velocity;
        Lifetime = lifetime;
    }
}

/// <summary>Emitted when a particle penetrates a collider.</summary>
/// <remarks>
/// Event delivery to managed scripts is not wired in this build; the type is
/// defined to match the particle spec section 13 surface. <see cref="CollidedNode"/>
/// is <c>null</c> when the hit cannot be attributed to a specific node.
/// </remarks>
public readonly struct ParticleCollisionEvent
{
    /// <summary>World-space contact point.</summary>
    public Vector3 Position { get; }

    /// <summary>World-space surface normal at the contact point.</summary>
    public Vector3 Normal { get; }

    /// <summary>The node the particle collided with, if known.</summary>
    public Node? CollidedNode { get; }

    /// <summary>Create a collision event.</summary>
    public ParticleCollisionEvent(Vector3 position, Vector3 normal, Node? collidedNode)
    {
        Position = position;
        Normal = normal;
        CollidedNode = collidedNode;
    }
}
