#nullable enable

using System.Numerics;

namespace Acacia.Engine.Water;

/// <summary>
/// Floats the entity's rigid body on the world's water. The body displaces water as a box
/// in its own frame, cut into <see cref="Resolution"/> by <see cref="Resolution"/> columns
/// along its Y; each column pushes up with the weight of the water it holds below the
/// surface over it, so the body rides the waves and rights itself when it heels, and the
/// water drags on each column as it moves through it. The box is metres in the body's
/// frame, as its colliders are, so the entity's scale does not apply. Only a dynamic body
/// is moved, and only in a game with 3D physics.
/// </summary>
public sealed partial class Buoyancy : Component3D
{
    /// <summary>The most columns the box is cut into along each side.</summary>
    public static int MaxResolution => 8;

    internal Buoyancy(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiBuoyancy ReadData()
    {
        FfiBuoyancy data;
        ThrowIfFailed(NativeMethods.acacia_water_buoyancy_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiBuoyancy data)
    {
        NativeErrors.ThrowIfRefused(
            NativeMethods.acacia_water_buoyancy_set(Entity, (nint)(&data)),
            "Buoyancy refused the value"
        );
    }

    /// <summary>Centre of the box that displaces water, in metres in the body's frame.</summary>
    public Vector3 Center
    {
        get => ToVector3(ReadData().Center);
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            FfiBuoyancy data = ReadData();
            data.Center = ToVec3(value);
            WriteData(data);
        }
    }

    /// <summary>Size of the box along the body's X, Y and Z, in metres.</summary>
    public Vector3 Size
    {
        get => ToVector3(ReadData().Size);
        set
        {
            RequirePositive(value, nameof(value));
            FfiBuoyancy data = ReadData();
            data.Size = ToVec3(value);
            WriteData(data);
        }
    }

    /// <summary>
    /// Columns the box is cut into along each of the body's X and Z, from 1 to
    /// <see cref="MaxResolution"/>. More columns follow shorter waves.
    /// </summary>
    public int Resolution
    {
        get => checked((int)ReadData().Resolution);
        set
        {
            if (value < 1 || value > MaxResolution)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    $"value must be between 1 and {MaxResolution}."
                );
            FfiBuoyancy data = ReadData();
            data.Resolution = (uint)value;
            WriteData(data);
        }
    }

    /// <summary>Density of the water the body displaces, in kg/m^3.</summary>
    public float WaterDensity
    {
        get => ReadData().WaterDensity;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiBuoyancy data = ReadData();
            data.WaterDensity = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// How fast the water slows the body, per second: fully submerged and left alone, its
    /// speed through the water falls by a factor of e every <c>1 / Drag</c> seconds.
    /// </summary>
    public float Drag
    {
        get => ReadData().Drag;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiBuoyancy data = ReadData();
            data.Drag = value;
            WriteData(data);
        }
    }

    private static void RequirePositive(Vector3 value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        if (value.X <= 0f || value.Y <= 0f || value.Z <= 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} components must be greater than zero.");
    }

    private static Vector3 ToVector3(Vec3 value) => new(value.X, value.Y, value.Z);

    private static Vec3 ToVec3(Vector3 value) =>
        new()
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native Buoyancy call failed", status));
    }
}
