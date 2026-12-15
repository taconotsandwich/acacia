#nullable enable

using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Lighting3D;

/// <summary>A planar area light with luminous power in lumens.</summary>
public sealed partial class RectLight : Component3D
{
    internal RectLight(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    private unsafe FfiLight ReadData()
    {
        FfiLight data;
        ThrowIfFailed(NativeMethods.acacia_light3d_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiLight data)
    {
        ThrowIfFailed(NativeMethods.acacia_light3d_set(Entity.Inner, (nint)(&data)));
    }

    public Color Color
    {
        get
        {
            unsafe
            {
                FfiLight data = ReadData();
                return new Color(data.ColorR, data.ColorG, data.ColorB);
            }
        }
        set
        {
            RuntimeReferenceGuards.RequireFiniteUnitColor(
                new System.Numerics.Vector4(value.R, value.G, value.B, value.A),
                nameof(value)
            );
            unsafe
            {
                FfiLight data = ReadData();
                data.ColorR = value.R;
                data.ColorG = value.G;
                data.ColorB = value.B;
                WriteData(data);
            }
        }
    }

    /// <summary>Luminous power in lumens.</summary>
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
                FfiLight data = ReadData();
                data.Intensity = value;
                WriteData(data);
            }
        }
    }

    public System.Numerics.Vector2 Size
    {
        get
        {
            unsafe
            {
                FfiLight data = ReadData();
                return new(data.SizeX, data.SizeY);
            }
        }
        set
        {
            RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                FfiLight data = ReadData();
                data.SizeX = value.X;
                data.SizeY = value.Y;
                WriteData(data);
            }
        }
    }

    public bool CastsShadows
    {
        get
        {
            unsafe
            {
                return ReadData().CastsShadows != 0;
            }
        }
        set
        {
            unsafe
            {
                FfiLight data = ReadData();
                data.CastsShadows = value ? (byte)1 : (byte)0;
                WriteData(data);
            }
        }
    }

    public bool ContactShadows
    {
        get
        {
            unsafe
            {
                return ReadData().ContactShadows != 0;
            }
        }
        set
        {
            unsafe
            {
                FfiLight data = ReadData();
                data.ContactShadows = value ? (byte)1 : (byte)0;
                WriteData(data);
            }
        }
    }

    public uint ShadowResolution
    {
        get
        {
            unsafe
            {
                return ReadData().ShadowResolution;
            }
        }
        set
        {
            if (value == 0)
                throw new ArgumentOutOfRangeException(nameof(value));
            unsafe
            {
                FfiLight data = ReadData();
                data.ShadowResolution = value;
                WriteData(data);
            }
        }
    }

    public float Range
    {
        get
        {
            unsafe
            {
                return ReadData().Range;
            }
        }
    }

    public float Luminance
    {
        get
        {
            unsafe
            {
                return ReadData().Luminance;
            }
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native RectLight call failed", status));
    }
}
