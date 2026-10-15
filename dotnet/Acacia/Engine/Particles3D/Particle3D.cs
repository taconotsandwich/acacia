using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles3D;

/// <summary>One live particle of a <see cref="ParticleSystem3D"/>, in world space.</summary>
/// <remarks>
/// Read with <see cref="CpuParticleSystem3D.GetParticles"/> and written back with
/// <see cref="CpuParticleSystem3D.SetParticles"/>. A written color, size or rotation
/// becomes the particle's start value, which over-lifetime modifiers keep
/// scaling.
/// </remarks>
public struct Particle3D
{
    /// <summary>World-space position.</summary>
    public Vector3 Position;

    /// <summary>World-space velocity, in units per second.</summary>
    public Vector3 Velocity;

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

    internal static Particle3D FromFfi(in FfiParticle particle) => new()
    {
        Position = new Vector3(particle.Position.X, particle.Position.Y, particle.Position.Z),
        Velocity = new Vector3(particle.Velocity.X, particle.Velocity.Y, particle.Velocity.Z),
        Color = new Vector4(particle.Color.R, particle.Color.G, particle.Color.B, particle.Color.A),
        Age = particle.Age,
        Lifetime = particle.Lifetime,
        Size = particle.Size,
        Rotation = particle.Rotation,
        AngularVelocity = particle.AngularVelocity,
    };

    internal readonly FfiParticle ToFfi()
    {
        RuntimeReferenceGuards.RequireFinite(Position, nameof(Position));
        RuntimeReferenceGuards.RequireFinite(Velocity, nameof(Velocity));
        RuntimeReferenceGuards.RequireFinite(Color, nameof(Color));
        RuntimeReferenceGuards.RequireNonNegative(Age, nameof(Age));
        RuntimeReferenceGuards.RequireNonNegative(Lifetime, nameof(Lifetime));
        RuntimeReferenceGuards.RequireNonNegative(Size, nameof(Size));
        RuntimeReferenceGuards.RequireFinite(Rotation, nameof(Rotation));
        RuntimeReferenceGuards.RequireFinite(AngularVelocity, nameof(AngularVelocity));
        return new FfiParticle
        {
            Position = new Vec3 { X = Position.X, Y = Position.Y, Z = Position.Z },
            Velocity = new Vec3 { X = Velocity.X, Y = Velocity.Y, Z = Velocity.Z },
            Color = new FfiColor { R = Color.X, G = Color.Y, B = Color.Z, A = Color.W },
            Age = Age,
            Lifetime = Lifetime,
            Size = Size,
            Rotation = Rotation,
            AngularVelocity = AngularVelocity,
        };
    }
}

/// <summary>
/// Per-call overrides for <see cref="ParticleSystem3D.Emit(int, in ParticleEmitParams3D)"/>.
/// </summary>
/// <remarks>
/// Every unset value keeps what the effect's own emission would give the
/// particle. Positions and velocities are in world space.
/// </remarks>
public readonly struct ParticleEmitParams3D
{
    /// <summary>
    /// Spawn position. Replaces the shape's position unless
    /// <see cref="ApplyShapeToPosition"/> is set.
    /// </summary>
    public Vector3? Position { get; init; }

    /// <summary>
    /// Start velocity. Replaces the shape direction times the start speed, and
    /// any inherited emitter velocity.
    /// </summary>
    public Vector3? Velocity { get; init; }

    /// <summary>Lifetime in seconds.</summary>
    public float? Lifetime { get; init; }

    /// <summary>Start size.</summary>
    public float? Size { get; init; }

    /// <summary>Start rotation in radians.</summary>
    public float? Rotation { get; init; }

    /// <summary>Angular velocity in radians per second.</summary>
    public float? AngularVelocity { get; init; }

    /// <summary>Start color, linear RGBA.</summary>
    public Vector4? Color { get; init; }

    /// <summary>
    /// Offset an overridden <see cref="Position"/> by the point the effect's
    /// shape samples (rotated with the system), instead of replacing it.
    /// </summary>
    public bool ApplyShapeToPosition { get; init; }

    internal FfiParticleEmitParams ToFfi()
    {
        var data = new FfiParticleEmitParams { Color = new FfiColor { R = 1f, G = 1f, B = 1f, A = 1f } };
        uint flags = 0;
        if (Position is Vector3 position)
        {
            RuntimeReferenceGuards.RequireFinite(position, nameof(Position));
            data.Position = new Vec3 { X = position.X, Y = position.Y, Z = position.Z };
            flags |= EmitFlags.Position;
        }
        if (Velocity is Vector3 velocity)
        {
            RuntimeReferenceGuards.RequireFinite(velocity, nameof(Velocity));
            data.Velocity = new Vec3 { X = velocity.X, Y = velocity.Y, Z = velocity.Z };
            flags |= EmitFlags.Velocity;
        }
        EmitFlags.Scalars(Lifetime, Size, Rotation, AngularVelocity, ref data, ref flags);
        if (Color is Vector4 color)
        {
            RuntimeReferenceGuards.RequireFinite(color, nameof(Color));
            data.Color = new FfiColor { R = color.X, G = color.Y, B = color.Z, A = color.W };
            flags |= EmitFlags.Color;
        }
        if (ApplyShapeToPosition)
            flags |= EmitFlags.ApplyShape;
        data.Flags = flags;
        return data;
    }
}
