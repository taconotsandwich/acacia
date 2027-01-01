using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles3D;

/// <summary>One live particle of a <see cref="ParticleSystem3D"/>, in world space.</summary>
/// <remarks>
/// Read with <see cref="CpuParticleSystem3D.Particles(Span{Particle3D})"/> and written back with
/// <see cref="CpuParticleSystem3D.SetParticles"/>. A written color, size or rotation
/// becomes the particle's start value, which over-lifetime modifiers keep
/// scaling and turning.
/// </remarks>
public struct Particle3D
{
    /// <summary>World-space position.</summary>
    public Vector3 Position { get; set; }

    /// <summary>World-space velocity, in units per second.</summary>
    public Vector3 Velocity { get; set; }

    /// <summary>Linear RGBA color; components may exceed 1 for HDR colors.</summary>
    public Vector4 Color { get; set; }

    /// <summary>Seconds since the particle spawned.</summary>
    public float Age { get; set; }

    /// <summary>Total lifetime in seconds; the particle dies once <see cref="Age"/> reaches it.</summary>
    public float Lifetime { get; set; }

    /// <summary>Size in world units.</summary>
    public float Size { get; set; }

    /// <summary>
    /// Orientation, a unit quaternion; the zero quaternion, the
    /// default, is no rotation. The effect's authored angles turn a particle
    /// about its +Y axis, which rolls a billboard and yaws a mesh.
    /// </summary>
    public Quaternion Rotation { get; set; }

    /// <summary>
    /// Angular velocity in radians per second about each axis of the
    /// particle's own frame.
    /// </summary>
    public Vector3 AngularVelocity { get; set; }

    /// <summary>Data a script gives the particle; the simulation never changes it.</summary>
    public Vector4 CustomData { get; set; }

    internal static unsafe Particle3D FromFfi(FfiParticle particle)
    {
        Vector4 rotation = EmitFlags.ReadLanes(particle.Rotation);
        return new()
        {
            Position = EmitFlags.FromVec3(particle.Position),
            Velocity = EmitFlags.FromVec3(particle.Velocity),
            Color = new Vector4(particle.Color.R, particle.Color.G, particle.Color.B, particle.Color.A),
            Age = particle.Age,
            Lifetime = particle.Lifetime,
            Size = particle.Size,
            Rotation = new Quaternion(rotation.X, rotation.Y, rotation.Z, rotation.W),
            AngularVelocity = EmitFlags.FromVec3(particle.AngularVelocity),
            CustomData = EmitFlags.ReadLanes(particle.CustomData),
        };
    }

    internal readonly FfiParticle ToFfi() =>
        EmitFlags.PackParticle(
            Position,
            Velocity,
            Color,
            Age,
            Lifetime,
            Size,
            EmitFlags.RotationLanes(Rotation),
            AngularVelocity,
            CustomData
        );
}
