using System.Numerics;

namespace Acacia.Engine.Particles;

/// <summary>The <c>FfiParticleEmitParams.Flags</c> bits.</summary>
internal static class EmitFlags
{
    internal const uint Position = 1;
    internal const uint Velocity = 2;
    internal const uint Lifetime = 4;
    internal const uint Size = 8;
    internal const uint Rotation = 16;
    internal const uint AngularVelocity = 32;
    internal const uint Color = 64;
    internal const uint ApplyShape = 128;
    internal const uint CustomData = 256;

    /// <summary>
    /// A 3D rotation in the four rotation lanes: the quaternion's X, Y, Z, W.
    /// The zero quaternion, a new <see cref="Quaternion"/>'s default, is no
    /// rotation.
    /// </summary>
    internal static Vector4 RotationLanes(Quaternion rotation)
    {
        Vector4 lanes = new(rotation.X, rotation.Y, rotation.Z, rotation.W);
        return lanes == Vector4.Zero ? new Vector4(0f, 0f, 0f, 1f) : lanes;
    }

    /// <summary>A 2D angle in the four rotation lanes: the angle, then zeros.</summary>
    internal static Vector4 RotationLanes(float angle) => new(angle, 0f, 0f, 0f);

    /// <summary>A 2D rate in the three angular-velocity lanes: the rate, then zeros.</summary>
    internal static Vector3 SpinLanes(float rate) => new(rate, 0f, 0f);

    internal static unsafe Vector4 ReadLanes(float* lanes) => new(lanes[0], lanes[1], lanes[2], lanes[3]);

    internal static unsafe void WriteLanes(float* lanes, Vector4 value)
    {
        lanes[0] = value.X;
        lanes[1] = value.Y;
        lanes[2] = value.Z;
        lanes[3] = value.W;
    }

    internal static Vector3 FromVec3(Vec3 value) => new(value.X, value.Y, value.Z);

    internal static Vec3 ToVec3(Vector3 value) =>
        new()
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };

    private static float RequireLifetime(float seconds) =>
        float.IsFinite(seconds) && seconds > 0f
            ? seconds
            : throw new ParticleSystemException(
                ParticleSystemError.EmitParamsOutOfRange,
                "Lifetime must be finite and above zero."
            );

    /// <summary>Copy the overrides both dimensions share.</summary>
    internal static unsafe void Shared(
        float? lifetime,
        float? size,
        Vector4? rotation,
        Vector3? angularVelocity,
        Vector4? customData,
        ref FfiParticleEmitParams data,
        ref uint flags
    )
    {
        if (lifetime is float seconds)
        {
            data.Lifetime = RequireLifetime(seconds);
            flags |= Lifetime;
        }
        if (size is float sized)
        {
            data.Size = ParticleSystemException.RequireNonNegative(
                sized,
                ParticleSystemError.EmitParamsOutOfRange,
                "Size"
            );
            flags |= Size;
        }
        if (rotation is Vector4 lanes)
        {
            ParticleSystemException.RequireFinite(lanes, ParticleSystemError.EmitParamsOutOfRange, "Rotation");
            fixed (float* target = data.Rotation)
            {
                WriteLanes(target, lanes);
            }
            flags |= Rotation;
        }
        if (angularVelocity is Vector3 spin)
        {
            ParticleSystemException.RequireFinite(spin, ParticleSystemError.EmitParamsOutOfRange, "AngularVelocity");
            data.AngularVelocity = ToVec3(spin);
            flags |= AngularVelocity;
        }
        if (customData is Vector4 custom)
        {
            ParticleSystemException.RequireFinite(custom, ParticleSystemError.EmitParamsOutOfRange, "CustomData");
            fixed (float* target = data.CustomData)
            {
                WriteLanes(target, custom);
            }
            flags |= CustomData;
        }
    }

    /// <summary>
    /// Pack a particle whose rotation is already in its lanes (see
    /// <see cref="RotationLanes(Quaternion)"/>).
    /// </summary>
    internal static unsafe FfiParticle PackParticle(
        Vector3 position,
        Vector3 velocity,
        Vector4 color,
        float age,
        float lifetime,
        float size,
        Vector4 rotation,
        Vector3 angularVelocity,
        Vector4 customData
    )
    {
        const ParticleSystemError refused = ParticleSystemError.ParticleOutOfRange;
        ParticleSystemException.RequireFinite(position, refused, "Position");
        ParticleSystemException.RequireFinite(velocity, refused, "Velocity");
        ParticleSystemException.RequireFinite(color, refused, "Color");
        ParticleSystemException.RequireNonNegative(age, refused, "Age");
        ParticleSystemException.RequireNonNegative(lifetime, refused, "Lifetime");
        ParticleSystemException.RequireNonNegative(size, refused, "Size");
        ParticleSystemException.RequireFinite(rotation, refused, "Rotation");
        ParticleSystemException.RequireFinite(angularVelocity, refused, "AngularVelocity");
        ParticleSystemException.RequireFinite(customData, refused, "CustomData");
        FfiParticle particle = new()
        {
            Position = ToVec3(position),
            Velocity = ToVec3(velocity),
            Color = new FfiColor
            {
                R = color.X,
                G = color.Y,
                B = color.Z,
                A = color.W,
            },
            AngularVelocity = ToVec3(angularVelocity),
            Age = age,
            Lifetime = lifetime,
            Size = size,
        };
        WriteLanes(particle.Rotation, rotation);
        WriteLanes(particle.CustomData, customData);
        return particle;
    }

    /// <summary>
    /// Pack emit overrides whose rotation and angular velocity are already in
    /// their lanes (see <see cref="RotationLanes(Quaternion)"/>).
    /// </summary>
    internal static FfiParticleEmitParams PackEmitParams(
        Vector3? position,
        Vector3? velocity,
        float? lifetime,
        float? size,
        Vector4? rotation,
        Vector3? angularVelocity,
        Vector4? color,
        Vector4? customData,
        bool applyShapeToPosition
    )
    {
        FfiParticleEmitParams data = new()
        {
            Color = new FfiColor
            {
                R = 1f,
                G = 1f,
                B = 1f,
                A = 1f,
            },
        };
        uint flags = 0;
        if (position is Vector3 pos)
        {
            ParticleSystemException.RequireFinite(pos, ParticleSystemError.EmitParamsOutOfRange, "Position");
            data.Position = ToVec3(pos);
            flags |= Position;
        }
        if (velocity is Vector3 vel)
        {
            ParticleSystemException.RequireFinite(vel, ParticleSystemError.EmitParamsOutOfRange, "Velocity");
            data.Velocity = ToVec3(vel);
            flags |= Velocity;
        }
        Shared(lifetime, size, rotation, angularVelocity, customData, ref data, ref flags);
        if (color is Vector4 col)
        {
            ParticleSystemException.RequireFinite(col, ParticleSystemError.EmitParamsOutOfRange, "Color");
            data.Color = new FfiColor
            {
                R = col.X,
                G = col.Y,
                B = col.Z,
                A = col.W,
            };
            flags |= Color;
        }
        if (applyShapeToPosition)
            flags |= ApplyShape;
        data.Flags = flags;
        return data;
    }
}
