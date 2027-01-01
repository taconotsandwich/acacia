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

    /// <summary>
    /// Whether this rect light casts shadows. Point, rect, and disc lights
    /// share a budget of 8 shadow-casting cubes; lights past the limit stay lit
    /// without a shadow.
    /// </summary>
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

    public int ShadowResolution
    {
        get
        {
            unsafe
            {
                return checked((int)ReadData().ShadowResolution);
            }
        }
        set
        {
            unsafe
            {
                FfiRectLight data = ReadData();
                data.ShadowResolution = (uint)Math.Max(value, 0);
                WriteData(data);
            }
        }
    }

    public bool UseColorTemperature
    {
        get => ReadData().UseColorTemperature != 0;
        set
        {
            var data = ReadData();
            data.UseColorTemperature = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    public float ColorTemperature
    {
        get => ReadData().ColorTemperature;
        set
        {
            var data = ReadData();
            data.ColorTemperature = value;
            WriteData(data);
        }
    }

    public ShadowBias? ShadowBias
    {
        get
        {
            var data = ReadData();
            return data.HasShadowBias != 0
                ? new ShadowBias
                {
                    Depth = data.ShadowBiasDepth,
                    Slope = data.ShadowBiasSlope,
                    Normal = data.ShadowBiasNormal,
                }
                : null;
        }
        set
        {
            var data = ReadData();
            if (value is { } bias)
            {
                data.HasShadowBias = 1;
                data.ShadowBiasDepth = bias.Depth;
                data.ShadowBiasSlope = bias.Slope;
                data.ShadowBiasNormal = bias.Normal;
            }
            else
            {
                data.HasShadowBias = 0;
                data.ShadowBiasDepth = 0f;
                data.ShadowBiasSlope = 0f;
                data.ShadowBiasNormal = 0f;
            }
            WriteData(data);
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

    /// <summary>
    /// Emitter-face cookie texture; <see cref="TextureRef.Empty"/> means no cookie.
    /// Reads unmirrored as seen from the light looking along local +Z with local +Y up
    /// (texture top at +Y, right at -X).
    /// </summary>
    public TextureRef Cookie
    {
        get => TextureRef.FromFfi(ReadData().Cookie);
        set
        {
            var data = ReadData();
            data.Cookie = value.ToFfi();
            WriteData(data);
        }
    }

    /// <summary>How this light splits direct and indirect lighting between runtime and baked GI.</summary>
    public LightBakeMode BakeMode => ReadData().BakeMode;

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native RectLight call failed", status));
    }
}
