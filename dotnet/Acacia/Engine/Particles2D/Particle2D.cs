using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles2D;

/// <summary>One live particle of a <see cref="ParticleSystem2D"/>, in world space.</summary>
/// <remarks>
/// Read with <see cref="CpuParticleSystem2D.Particles(Span{Particle2D})"/> and written back with
/// <see cref="CpuParticleSystem2D.SetParticles"/>. A written color, size or rotation
/// becomes the particle's start value, which over-lifetime modifiers keep
/// scaling.
/// </remarks>
public struct Particle2D
{
    /// <summary>World-space position.</summary>
    public Vector2 Position;

    /// <summary>World-space velocity, in units per second.</summary>
    public Vector2 Velocity;

    /// <summary>Linear RGBA color; components may exceed 1 for HDR colors.</summary>
    public Vector4 Color;

    /// <summary>Seconds since the particle spawned.</summary>
    public float Age;

    /// <summary>Total lifetime in seconds; the particle dies once <see cref="Age"/> reaches it.</summary>
    public float Lifetime;

    /// <summary>Size in world units.</summary>
    public float Size;

    /// <summary>Rotation in radians.</summary>
    public float Rotation;

    /// <summary>Angular velocity in radians per second.</summary>
    public float AngularVelocity;

    internal static Particle2D FromFfi(in FfiParticle particle) =>
        new()
        {
            Position = new Vector2(particle.Position.X, particle.Position.Y),
            Velocity = new Vector2(particle.Velocity.X, particle.Velocity.Y),
            Color = new Vector4(particle.Color.R, particle.Color.G, particle.Color.B, particle.Color.A),
            Age = particle.Age,
            Lifetime = particle.Lifetime,
            Size = particle.Size,
            Rotation = particle.Rotation,
            AngularVelocity = particle.AngularVelocity,
        };

    internal readonly FfiParticle ToFfi() =>
        EmitFlags.PackParticle(
            new Vector3(Position.X, Position.Y, 0f),
            new Vector3(Velocity.X, Velocity.Y, 0f),
            Color,
            Age,
            Lifetime,
            Size,
            Rotation,
            AngularVelocity
        );
}
