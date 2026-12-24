#nullable enable

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A 2D point light that emits in all directions from a single world-space
/// position. Attenuates over distance according to <see cref="Radius"/> and
/// <see cref="Falloff"/>.
///
/// Corresponds to the Rust <c>PointLight2D</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed partial class PointLight2D : Component2D
{
    internal PointLight2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    private unsafe FfiPointLight2D ReadData()
    {
        FfiPointLight2D data;
        ThrowIfFailed(NativeMethods.acacia_point_light2d_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiPointLight2D data)
    {
        ThrowIfFailed(NativeMethods.acacia_point_light2d_set(Entity, (nint)(&data)));
    }

    /// <summary>Light color red channel (linear RGB, 0-1).</summary>
    public float ColorR
    {
        get
        {
            unsafe
            {
                return ReadData().ColorR;
            }
        }
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            unsafe
            {
                FfiPointLight2D data = ReadData();
                data.ColorR = value;
                WriteData(data);
            }
        }
    }

    /// <summary>Light color green channel (linear RGB, 0-1).</summary>
    public float ColorG
    {
        get
        {
            unsafe
            {
                return ReadData().ColorG;
            }
        }
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            unsafe
            {
                FfiPointLight2D data = ReadData();
                data.ColorG = value;
                WriteData(data);
            }
        }
    }

    /// <summary>Light color blue channel (linear RGB, 0-1).</summary>
    public float ColorB
    {
        get
        {
            unsafe
            {
                return ReadData().ColorB;
            }
        }
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            unsafe
            {
                FfiPointLight2D data = ReadData();
                data.ColorB = value;
                WriteData(data);
            }
        }
    }

    /// <summary>Linear intensity multiplier.</summary>
    public float Intensity
    {
        get
        {
            unsafe
            {
                return ReadData().Intensity;
            }
        }
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiPointLight2D data = ReadData();
                data.Intensity = value;
                WriteData(data);
            }
        }
    }

    /// <summary>Attenuation cutoff distance in world units.</summary>
    public float Radius
    {
        get
        {
            unsafe
            {
                return ReadData().Radius;
            }
        }
        set
        {
            value = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                FfiPointLight2D data = ReadData();
                data.Radius = value;
                WriteData(data);
            }
        }
    }

    /// <summary>Falloff exponent: 1.0 = linear, 2.0 = quadratic.</summary>
    public float Falloff
    {
        get
        {
            unsafe
            {
                return ReadData().Falloff;
            }
        }
        set
        {
            value = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                FfiPointLight2D data = ReadData();
                data.Falloff = value;
                WriteData(data);
            }
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native PointLight2D call failed", status));
    }
}
