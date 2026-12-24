#nullable enable

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A 2D directional light that illuminates the whole world from a fixed
/// direction, analogous to sunlight. Direction is a normalized 2D vector
/// representing the direction the light travels (not the direction it faces).
///
/// Corresponds to the Rust <c>DirectionalLight2D</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed partial class DirectionalLight2D : Component2D
{
    internal DirectionalLight2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    private unsafe FfiDirectionalLight2D ReadData()
    {
        FfiDirectionalLight2D data;
        ThrowIfFailed(NativeMethods.acacia_directional_light2d_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiDirectionalLight2D data)
    {
        ThrowIfFailed(NativeMethods.acacia_directional_light2d_set(Entity, (nint)(&data)));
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
                FfiDirectionalLight2D data = ReadData();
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
                FfiDirectionalLight2D data = ReadData();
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
                FfiDirectionalLight2D data = ReadData();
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
                FfiDirectionalLight2D data = ReadData();
                data.Intensity = value;
                WriteData(data);
            }
        }
    }

    /// <summary>
    /// Normalized direction the light travels (X component).
    /// Default points straight down: (0, -1).
    /// </summary>
    public float DirectionX
    {
        get
        {
            unsafe
            {
                return ReadData().DirectionX;
            }
        }
        set
        {
            value = RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            unsafe
            {
                FfiDirectionalLight2D data = ReadData();
                data.DirectionX = value;
                WriteData(data);
            }
        }
    }

    /// <summary>
    /// Normalized direction the light travels (Y component).
    /// Default points straight down: (0, -1).
    /// </summary>
    public float DirectionY
    {
        get
        {
            unsafe
            {
                return ReadData().DirectionY;
            }
        }
        set
        {
            value = RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            unsafe
            {
                FfiDirectionalLight2D data = ReadData();
                data.DirectionY = value;
                WriteData(data);
            }
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native DirectionalLight2D call failed", status));
    }
}
