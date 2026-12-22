using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles2D;

/// <summary>
/// Per-call overrides for <see cref="ParticleSystem2D.Emit(int, in ParticleEmitParams2D)"/>.
/// </summary>
/// <remarks>
/// Every unset value keeps what the effect's own emission would give the
/// particle. Positions and velocities are in world space.
/// </remarks>
public readonly struct ParticleEmitParams2D
{
    /// <summary>
    /// Spawn position. Replaces the shape's position unless
    /// <see cref="ApplyShapeToPosition"/> is set.
    /// </summary>
    public Vector2? Position { get; init; }

    /// <summary>
    /// Start velocity. Replaces the shape direction times the start speed, and
    /// any inherited emitter velocity.
    /// </summary>
    public Vector2? Velocity { get; init; }

    /// <summary>Lifetime in seconds.</summary>
    public float? Lifetime { get; init; }

    /// <summary>Start size.</summary>
    public float? Size { get; init; }

    /// <summary>Start rotation in radians, counterclockwise.</summary>
    public float? Rotation { get; init; }

    /// <summary>Angular velocity in radians per second, counterclockwise.</summary>
    public float? AngularVelocity { get; init; }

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
            Position is Vector2 position ? new Vector3(position.X, position.Y, 0f) : null,
            Velocity is Vector2 velocity ? new Vector3(velocity.X, velocity.Y, 0f) : null,
            Lifetime,
            Size,
            Rotation is float rotation ? EmitFlags.RotationLanes(rotation) : null,
            AngularVelocity is float rate ? EmitFlags.SpinLanes(rate) : null,
            Color,
            CustomData,
            ApplyShapeToPosition
        );
}
