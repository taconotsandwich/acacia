#nullable enable
using Acacia.Engine;

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A constant background light that applies uniformly to all lit sprites.
///
/// Unlike 3D ambient, this is a per-entity component rather than a global
/// resource, so worlds can have ambient light authored via the node editor
/// alongside other entities. The renderer accumulates all live
/// <c>AmbientLight2D</c> components each frame.
///
/// Corresponds to the Rust <c>AmbientLight2D</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed class AmbientLight2D : Component2D
{
    internal AmbientLight2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    private unsafe FfiLight2D ReadData()
    {
        FfiLight2D data;
        ThrowIfFailed(NativeMethodsLight2D.acacia_light2d_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiLight2D data)
    {
        ThrowIfFailed(NativeMethodsLight2D.acacia_light2d_set(Entity.Inner, (nint)(&data)));
    }

    public override bool Enabled
    {
        get { unsafe { return RuntimeReferenceGuards.ReadBoolByte(ReadData().Enabled, nameof(Enabled)); } }
        set { unsafe { FfiLight2D data = ReadData(); data.Enabled = value ? (byte)1 : (byte)0; WriteData(data); } }
    }

    /// <summary>Light color red channel (linear RGB, 0-1).</summary>
    public float ColorR
    {
        get { unsafe { return ReadData().ColorR; } }
        set { value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value)); unsafe { FfiLight2D data = ReadData(); data.ColorR = value; WriteData(data); } }
    }

    /// <summary>Light color green channel (linear RGB, 0-1).</summary>
    public float ColorG
    {
        get { unsafe { return ReadData().ColorG; } }
        set { value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value)); unsafe { FfiLight2D data = ReadData(); data.ColorG = value; WriteData(data); } }
    }

    /// <summary>Light color blue channel (linear RGB, 0-1).</summary>
    public float ColorB
    {
        get { unsafe { return ReadData().ColorB; } }
        set { value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value)); unsafe { FfiLight2D data = ReadData(); data.ColorB = value; WriteData(data); } }
    }

    /// <summary>Linear intensity multiplier.</summary>
    public float Intensity
    {
        get { unsafe { return ReadData().Intensity; } }
        set { value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value)); unsafe { FfiLight2D data = ReadData(); data.Intensity = value; WriteData(data); } }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native AmbientLight2D call failed", status));
    }
}
