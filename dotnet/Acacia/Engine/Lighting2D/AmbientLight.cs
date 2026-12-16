#nullable enable

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A constant background light that applies uniformly to all lit sprites.
///
/// Unlike 3D ambient, this is a per-entity component rather than a global
/// resource, so worlds can have ambient light authored via the node editor
/// alongside other entities. The renderer accumulates all live
/// <c>AmbientLight</c> components each frame.
///
/// Corresponds to the Rust <c>AmbientLight</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed partial class AmbientLight : Component2D
{
    internal AmbientLight(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }

    private unsafe FfiLight2D ReadData()
    {
        FfiLight2D data;
        ThrowIfFailed(NativeMethods.acacia_light2d_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiLight2D data)
    {
        ThrowIfFailed(NativeMethods.acacia_light2d_set(Entity.Inner, (nint)(&data)));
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
                FfiLight2D data = ReadData();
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
                FfiLight2D data = ReadData();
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
                FfiLight2D data = ReadData();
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
                FfiLight2D data = ReadData();
                data.Intensity = value;
                WriteData(data);
            }
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native AmbientLight call failed", status));
    }
}
