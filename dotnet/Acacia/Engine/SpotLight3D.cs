#nullable enable
namespace Acacia.Engine;

/// <summary>A spot light that emits light in a cone from a single point.</summary>
public sealed class SpotLight3D : Component3D
{
    internal SpotLight3D(EntityRef entity) { Entity = entity; Transform3D = Transform3D.For(entity.Inner); }

    private unsafe FfiLight ReadData()
    {
        FfiLight data;
        ThrowIfFailed(NativeMethods.acacia_light_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiLight data)
    {
        ThrowIfFailed(NativeMethods.acacia_light_set(Entity.Inner, (nint)(&data)));
    }

    /// <summary>Light color red channel (linear RGB, 0-1).</summary>
    public float ColorR
    {
        get { unsafe { return ReadData().ColorR; } }
        set { unsafe { FfiLight data = ReadData(); data.ColorR = value; WriteData(data); } }
    }

    /// <summary>Light color green channel (linear RGB, 0-1).</summary>
    public float ColorG
    {
        get { unsafe { return ReadData().ColorG; } }
        set { unsafe { FfiLight data = ReadData(); data.ColorG = value; WriteData(data); } }
    }

    /// <summary>Light color blue channel (linear RGB, 0-1).</summary>
    public float ColorB
    {
        get { unsafe { return ReadData().ColorB; } }
        set { unsafe { FfiLight data = ReadData(); data.ColorB = value; WriteData(data); } }
    }

    /// <summary>Luminous power in lumens.</summary>
    public float Intensity
    {
        get { unsafe { return ReadData().Intensity; } }
        set { unsafe { FfiLight data = ReadData(); data.Intensity = value; WriteData(data); } }
    }

    /// <summary>Attenuation cutoff distance.</summary>
    public float Range
    {
        get { unsafe { return ReadData().Range; } }
        set { unsafe { FfiLight data = ReadData(); data.Range = value; WriteData(data); } }
    }

    /// <summary>Inner cone angle in radians (full intensity within this cone).</summary>
    public float InnerAngle
    {
        get { unsafe { return ReadData().InnerAngle; } }
        set { unsafe { FfiLight data = ReadData(); data.InnerAngle = value; WriteData(data); } }
    }

    /// <summary>Outer cone angle in radians (light fades to zero at this cone).</summary>
    public float OuterAngle
    {
        get { unsafe { return ReadData().OuterAngle; } }
        set { unsafe { FfiLight data = ReadData(); data.OuterAngle = value; WriteData(data); } }
    }

    public override bool Enabled
    {
        get { unsafe { return ReadData().Enabled != 0; } }
        set { unsafe { FfiLight data = ReadData(); data.Enabled = value ? (byte)1 : (byte)0; WriteData(data); } }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native SpotLight3D call failed", status));
    }
}
