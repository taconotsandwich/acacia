using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles3D;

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

    /// <summary>Start orientation, a unit quaternion; the zero quaternion is no rotation.</summary>
    public Quaternion? Rotation { get; init; }

    /// <summary>
    /// Angular velocity in radians per second about each axis of the
    /// particle's own frame.
    /// </summary>
    public Vector3? AngularVelocity { get; init; }

    /// <summary>Start color, linear RGBA.</summary>
    public Vector4? Color { get; init; }

    /// <summary>The particles' custom data.</summary>
    public Vector4? CustomData { get; init; }

    /// <summary>
    /// Offset an overridden <see cref="Position"/> by the point the effect's
    /// shape samples (rotated with the system), instead of replacing it.
    /// </summary>
    public bool ApplyShapeToPosition { get; init; }

    internal FfiParticleEmitParams ToFfi() =>
        EmitFlags.PackEmitParams(
            Position,
            Velocity,
            Lifetime,
            Size,
            Rotation is Quaternion rotation ? EmitFlags.RotationLanes(rotation) : null,
            AngularVelocity,
            Color,
            CustomData,
            ApplyShapeToPosition
        );
}
