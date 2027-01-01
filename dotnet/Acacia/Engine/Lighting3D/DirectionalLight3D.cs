#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Lighting3D;

/// <summary>A directional light (like the sun) that illuminates all objects equally from a direction.</summary>
public sealed partial class DirectionalLight3D : Component3D
{
    internal DirectionalLight3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiDirectionalLight3D ReadData()
    {
        FfiDirectionalLight3D data;
        ThrowIfFailed(NativeMethods.acacia_directional_light3d_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiDirectionalLight3D data)
    {
        Light3DException.ThrowIfFailed(
            NativeMethods.acacia_directional_light3d_set(Entity, (nint)(&data)),
            "Native DirectionalLight3D call failed"
        );
    }

    /// <summary>Light color, encoded in sRGB; the alpha is ignored.</summary>
    public Color Color
    {
        get
        {
            unsafe
            {
                FfiDirectionalLight3D data = ReadData();
                return new Color(data.ColorR, data.ColorG, data.ColorB);
            }
        }
        set
        {
            unsafe
            {
                FfiDirectionalLight3D data = ReadData();
                data.ColorR = value.R;
                data.ColorG = value.G;
                data.ColorB = value.B;
                WriteData(data);
            }
        }
    }

    /// <summary>Light intensity in lux.</summary>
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
                FfiDirectionalLight3D data = ReadData();
                data.Intensity = value;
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
                FfiDirectionalLight3D data = ReadData();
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
                FfiDirectionalLight3D data = ReadData();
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
                FfiDirectionalLight3D data = ReadData();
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

    public float VolumetricIntensity
    {
        get => ReadData().VolumetricIntensity;
        set
        {
            var data = ReadData();
            data.VolumetricIntensity = value;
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

    public AtmosphereLight AtmosphereLight
    {
        get => ReadData().AtmosphereLight;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            var data = ReadData();
            data.AtmosphereLight = value;
            WriteData(data);
        }
    }

    public float AngularDiameter
    {
        get
        {
            unsafe
            {
                return ReadData().AngularDiameter;
            }
        }
        set
        {
            unsafe
            {
                FfiDirectionalLight3D data = ReadData();
                data.AngularDiameter = value;
                WriteData(data);
            }
        }
    }

    /// <summary>
    /// Projected cookie texture tiled across the light's plane; <see cref="TextureRef.Empty"/> means no cookie.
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

    /// <summary>World-space tile size of <see cref="Cookie"/> in metres along local X and Y.</summary>
    public System.Numerics.Vector2 CookieSize
    {
        get
        {
            var data = ReadData();
            return new(data.CookieSizeX, data.CookieSizeY);
        }
        set
        {
            var data = ReadData();
            data.CookieSizeX = value.X;
            data.CookieSizeY = value.Y;
            WriteData(data);
        }
    }

    /// <summary>How this light splits direct and indirect lighting between runtime and baked GI.</summary>
    public LightBakeMode BakeMode => ReadData().BakeMode;

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native DirectionalLight3D call failed", status));
    }
}
