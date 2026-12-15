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

    /// <summary>Copy the scalar overrides both dimensions share.</summary>
    internal static void Scalars(
        float? lifetime,
        float? size,
        float? rotation,
        float? angularVelocity,
        ref FfiParticleEmitParams data,
        ref uint flags
    )
    {
        if (lifetime is float seconds)
        {
            data.Lifetime = RuntimeReferenceGuards.RequirePositive(seconds, "Lifetime");
            flags |= Lifetime;
        }
        if (size is float sized)
        {
            data.Size = RuntimeReferenceGuards.RequireNonNegative(sized, "Size");
            flags |= Size;
        }
        if (rotation is float radians)
        {
            data.Rotation = RuntimeReferenceGuards.RequireFinite(radians, "Rotation");
            flags |= Rotation;
        }
        if (angularVelocity is float spin)
        {
            data.AngularVelocity = RuntimeReferenceGuards.RequireFinite(spin, "AngularVelocity");
            flags |= AngularVelocity;
        }
    }

    internal static FfiParticle PackParticle(
        Vector3 position,
        Vector3 velocity,
        Vector4 color,
        float age,
        float lifetime,
        float size,
        float rotation,
        float angularVelocity
    )
    {
        RuntimeReferenceGuards.RequireFinite(position, "Position");
        RuntimeReferenceGuards.RequireFinite(velocity, "Velocity");
        RuntimeReferenceGuards.RequireFinite(color, "Color");
        RuntimeReferenceGuards.RequireNonNegative(age, "Age");
        RuntimeReferenceGuards.RequireNonNegative(lifetime, "Lifetime");
        RuntimeReferenceGuards.RequireNonNegative(size, "Size");
        RuntimeReferenceGuards.RequireFinite(rotation, "Rotation");
        RuntimeReferenceGuards.RequireFinite(angularVelocity, "AngularVelocity");
        return new FfiParticle
        {
            Position = new Vec3
            {
                X = position.X,
                Y = position.Y,
                Z = position.Z,
            },
            Velocity = new Vec3
            {
                X = velocity.X,
                Y = velocity.Y,
                Z = velocity.Z,
            },
            Color = new FfiColor
            {
                R = color.X,
                G = color.Y,
                B = color.Z,
                A = color.W,
            },
            Age = age,
            Lifetime = lifetime,
            Size = size,
            Rotation = rotation,
            AngularVelocity = angularVelocity,
        };
    }

    internal static FfiParticleEmitParams PackEmitParams(
        Vector3? position,
        Vector3? velocity,
        float? lifetime,
        float? size,
        float? rotation,
        float? angularVelocity,
        Vector4? color,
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
            RuntimeReferenceGuards.RequireFinite(pos, "Position");
            data.Position = new Vec3
            {
                X = pos.X,
                Y = pos.Y,
                Z = pos.Z,
            };
            flags |= Position;
        }
        if (velocity is Vector3 vel)
        {
            RuntimeReferenceGuards.RequireFinite(vel, "Velocity");
            data.Velocity = new Vec3
            {
                X = vel.X,
                Y = vel.Y,
                Z = vel.Z,
            };
            flags |= Velocity;
        }
        Scalars(lifetime, size, rotation, angularVelocity, ref data, ref flags);
        if (color is Vector4 col)
        {
            RuntimeReferenceGuards.RequireFinite(col, "Color");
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
