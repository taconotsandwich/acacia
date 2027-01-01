#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Lighting3D;

/// <summary>A point light that emits light in all directions from a single point.</summary>
public sealed partial class PointLight3D : Component3D
{
    internal PointLight3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiPointLight3D ReadData()
    {
        FfiPointLight3D data;
        ThrowIfFailed(NativeMethods.acacia_point_light3d_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiPointLight3D data)
    {
        Light3DException.ThrowIfFailed(
            NativeMethods.acacia_point_light3d_set(Entity, (nint)(&data)),
            "Native PointLight3D call failed"
        );
    }

    /// <summary>Light color, encoded in sRGB; the alpha is ignored.</summary>
    public Color Color
    {
        get
        {
            unsafe
            {
                FfiPointLight3D data = ReadData();
                return new Color(data.ColorR, data.ColorG, data.ColorB);
            }
        }
        set
        {
            unsafe
            {
                FfiPointLight3D data = ReadData();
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
                FfiPointLight3D data = ReadData();
                data.Intensity = value;
                WriteData(data);
            }
        }
    }

    /// <summary>Attenuation cutoff distance.</summary>
    public float Range
    {
        get
        {
            unsafe
            {
                return ReadData().Range;
            }
        }
        set
        {
            unsafe
            {
                FfiPointLight3D data = ReadData();
                data.Range = value;
                WriteData(data);
            }
        }
    }

    /// <summary>
    /// Whether this point light casts shadows. Point, rect, and disc lights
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
                FfiPointLight3D data = ReadData();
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
                FfiPointLight3D data = ReadData();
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
                FfiPointLight3D data = ReadData();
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

    public float SourceRadius
    {
        get
        {
            unsafe
            {
                return ReadData().SourceRadius;
            }
        }
        set
        {
            unsafe
            {
                FfiPointLight3D data = ReadData();
                data.SourceRadius = value;
                WriteData(data);
            }
        }
    }

    /// <summary>
    /// Projected equirectangular cookie texture; <see cref="TextureRef.Empty"/> means no cookie.
    /// Mapped in light-local space with <c>u = fract(atan2(z, x) / (2 * pi))</c> and <c>v = acos(y) / pi</c>
    /// (+Y at top, -Y at bottom, unmirrored as seen from inside the light looking outward).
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

    /// <summary>Photometric IES profile texture; <see cref="TextureRef.Empty"/> means uniform emission.</summary>
    public TextureRef IesProfile
    {
        get => TextureRef.FromFfi(ReadData().IesProfile);
        set
        {
            var data = ReadData();
            data.IesProfile = value.ToFfi();
            WriteData(data);
        }
    }

    /// <summary>How this light splits direct and indirect lighting between runtime and baked GI.</summary>
    public LightBakeMode BakeMode => ReadData().BakeMode;

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native PointLight3D call failed", status));
    }
}
