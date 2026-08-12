#nullable enable
using Acacia.Engine;

namespace Acacia.Engine.Lighting3D;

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
        set { value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value)); unsafe { FfiLight data = ReadData(); data.ColorR = value; WriteData(data); } }
    }

    /// <summary>Light color green channel (linear RGB, 0-1).</summary>
    public float ColorG
    {
        get { unsafe { return ReadData().ColorG; } }
        set { value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value)); unsafe { FfiLight data = ReadData(); data.ColorG = value; WriteData(data); } }
    }

    /// <summary>Light color blue channel (linear RGB, 0-1).</summary>
    public float ColorB
    {
        get { unsafe { return ReadData().ColorB; } }
        set { value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value)); unsafe { FfiLight data = ReadData(); data.ColorB = value; WriteData(data); } }
    }

    /// <summary>Luminous power in lumens.</summary>
    public float Intensity
    {
        get { unsafe { return ReadData().Intensity; } }
        set { value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value)); unsafe { FfiLight data = ReadData(); data.Intensity = value; WriteData(data); } }
    }

    /// <summary>Attenuation cutoff distance.</summary>
    public float Range
    {
        get { unsafe { return ReadData().Range; } }
        set { value = RuntimeReferenceGuards.RequirePositive(value, nameof(value)); unsafe { FfiLight data = ReadData(); data.Range = value; WriteData(data); } }
    }

    /// <summary>Inner cone angle in radians (full intensity within this cone).</summary>
    public float InnerAngle
    {
        get { unsafe { return ReadData().InnerAngle; } }
        set { value = RequireSpotAngle(value, nameof(value)); unsafe { FfiLight data = ReadData(); if (value > data.OuterAngle) throw new ArgumentOutOfRangeException(nameof(value), "Inner angle cannot exceed outer angle."); data.InnerAngle = value; WriteData(data); } }
    }

    /// <summary>Outer cone angle in radians (light fades to zero at this cone).</summary>
    public float OuterAngle
    {
        get { unsafe { return ReadData().OuterAngle; } }
        set { value = RequireSpotAngle(value, nameof(value)); unsafe { FfiLight data = ReadData(); if (value < data.InnerAngle) throw new ArgumentOutOfRangeException(nameof(value), "Outer angle cannot be smaller than inner angle."); data.OuterAngle = value; WriteData(data); } }
    }

    private static float RequireSpotAngle(float value, string paramName)
    {
        if (!float.IsFinite(value) || value < 0f || value > MathF.PI)
            throw new ArgumentOutOfRangeException(paramName, value, "Spot light angles must be finite values between 0 and PI radians.");
        return value;
    }

    public override bool Enabled
    {
        get { unsafe { return RuntimeReferenceGuards.ReadBoolByte(ReadData().Enabled, nameof(Enabled)); } }
        set { unsafe { FfiLight data = ReadData(); data.Enabled = value ? (byte)1 : (byte)0; WriteData(data); } }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native SpotLight3D call failed", status));
    }
}
