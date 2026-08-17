#nullable enable
using Acacia.Engine;

namespace Acacia.Engine.Lighting3D;

/// <summary>A point light that emits light in all directions from a single point.</summary>
public sealed class PointLight3D : Component3D
{
    internal PointLight3D(EntityRef entity) { Entity = entity; Transform3D = Transform3D.For(entity.Inner); }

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

    public override bool Enabled
    {
        get { unsafe { return RuntimeReferenceGuards.ReadBoolByte(ReadData().Enabled, nameof(Enabled)); } }
        set { unsafe { FfiLight data = ReadData(); data.Enabled = value ? (byte)1 : (byte)0; WriteData(data); } }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native PointLight3D call failed", status));
    }
}
