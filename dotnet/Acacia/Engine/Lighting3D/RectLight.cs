#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Lighting3D;

/// <summary>A planar area light with luminous power in lumens.</summary>
public sealed partial class RectLight : Component3D
{
    internal RectLight(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiRectLight ReadData()
    {
        FfiRectLight data;
        ThrowIfFailed(NativeMethods.acacia_rect_light_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiRectLight data)
    {
        Light3DException.ThrowIfFailed(
            NativeMethods.acacia_rect_light_set(Entity, (nint)(&data)),
            "Native RectLight call failed"
        );
    }

    /// <summary>Light color, encoded in sRGB; the alpha is ignored.</summary>
    public Color Color
    {
        get
        {
            unsafe
            {
                FfiRectLight data = ReadData();
                return new Color(data.ColorR, data.ColorG, data.ColorB);
            }
        }
        set
        {
            unsafe
            {
                FfiRectLight data = ReadData();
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
            unsafe
            {
                FfiRectLight data = ReadData();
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
                FfiRectLight data = ReadData();
                return new(data.SizeX, data.SizeY);
            }
        }
        set
        {
            unsafe
            {
                FfiRectLight data = ReadData();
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
                FfiRectLight data = ReadData();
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
                FfiRectLight data = ReadData();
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
            unsafe
            {
                FfiRectLight data = ReadData();
                data.ShadowResolution = value;
                WriteData(data);
            }
        }
    }

    public RenderLayerMask LayerMask
    {
        get => new(ReadData().LayerMask);
        set
        {
            var data = ReadData();
            if (data.LayerMask == value.Value)
                return;
            data.LayerMask = value.Value;
            WriteData(data);
        }
    }

    public float Range
    {
        get
        {
            unsafe
            {
                float range;
                ThrowIfFailed(NativeMethods.acacia_rect_light_get_range(Entity, (nint)(&range)));
                return range;
            }
        }
    }

    public float Luminance
    {
        get
        {
            unsafe
            {
                float luminance;
                ThrowIfFailed(NativeMethods.acacia_rect_light_get_luminance(Entity, (nint)(&luminance)));
                return luminance;
            }
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native RectLight call failed", status));
    }
}
