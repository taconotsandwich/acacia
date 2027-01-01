#nullable enable

using System.Numerics;

namespace Acacia.Engine.Water;

/// <summary>
/// A body of water whose waves the wind raises. The surface rests level at the entity's
/// world height and its waves are laid out from the entity's position; a lake's footprint
/// is centred on it along world X and Z. The same surface raises the same sea on every
/// machine. Distances are metres and speeds metres per second.
/// </summary>
public sealed partial class WaterSurface : Component3D
{
    internal WaterSurface(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiWaterSurface ReadData()
    {
        FfiWaterSurface data;
        ThrowIfFailed(NativeMethods.acacia_water_surface_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiWaterSurface data)
    {
        NativeErrors.ThrowIfRefused(
            NativeMethods.acacia_water_surface_set(Entity, (nint)(&data)),
            "WaterSurface refused the value"
        );
    }

    /// <summary>Whether the water is open or enclosed.</summary>
    public WaterKind Kind
    {
        get => (WaterKind)ReadData().Kind;
        set
        {
            if (value is not (WaterKind.Ocean or WaterKind.Lake))
                throw new ArgumentOutOfRangeException(nameof(value), value, "value must be Ocean or Lake.");
            FfiWaterSurface data = ReadData();
            data.Kind = (uint)value;
            WriteData(data);
        }
    }

    /// <summary>Wind speed ten metres above the water, in m/s.</summary>
    public float WindSpeed
    {
        get => ReadData().WindSpeed;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiWaterSurface data = ReadData();
            data.WindSpeed = value;
            WriteData(data);
        }
    }

    /// <summary>Direction the wind blows towards, in radians from world +X towards world +Z.</summary>
    public float WindDirection
    {
        get => ReadData().WindDirection;
        set
        {
            value = RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            FfiWaterSurface data = ReadData();
            data.WindDirection = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// Distance the wind has blown over open water, in metres. A lake's waves never see
    /// more than its longest side.
    /// </summary>
    public float Fetch
    {
        get => ReadData().Fetch;
        set
        {
            value = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            FfiWaterSurface data = ReadData();
            data.Fetch = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// How far the waves pull the water towards their crests: 0 is rounded, 1 the full sideways motion.
    /// </summary>
    public float Choppiness
    {
        get => ReadData().Choppiness;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiWaterSurface data = ReadData();
            data.Choppiness = value;
            WriteData(data);
        }
    }

    /// <summary>The draw of the random phases the waves start from.</summary>
    public uint Seed
    {
        get => ReadData().Seed;
        set
        {
            FfiWaterSurface data = ReadData();
            data.Seed = value;
            WriteData(data);
        }
    }

    /// <summary>Light the water absorbs, per metre, for red, green and blue.</summary>
    public Vector3 Absorption
    {
        get => ToVector3(ReadData().Absorption);
        set
        {
            RequireNonNegative(value, nameof(value));
            FfiWaterSurface data = ReadData();
            data.Absorption = ToVec3(value);
            WriteData(data);
        }
    }

    /// <summary>Light the water scatters, per metre, for red, green and blue.</summary>
    public Vector3 Scattering
    {
        get => ToVector3(ReadData().Scattering);
        set
        {
            RequireNonNegative(value, nameof(value));
            FfiWaterSurface data = ReadData();
            data.Scattering = ToVec3(value);
            WriteData(data);
        }
    }

    /// <summary>Size of a lake along world X and Z, in metres. An ocean ignores it.</summary>
    public Vector2 Footprint
    {
        get
        {
            Vec2 footprint = ReadData().Footprint;
            return new Vector2(footprint.X, footprint.Y);
        }
        set
        {
            RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            FfiWaterSurface data = ReadData();
            data.Footprint = new Vec2 { X = value.X, Y = value.Y };
            WriteData(data);
        }
    }

    private static void RequireNonNegative(Vector3 value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        if (value.X < 0f || value.Y < 0f || value.Z < 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} components must be non-negative.");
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
            throw new InvalidOperationException(NativeErrors.Describe("Native WaterSurface call failed", status));
    }
}
