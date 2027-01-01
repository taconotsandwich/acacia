#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Lighting3D;

/// <summary>A spot light that emits light in a cone from a single point.</summary>
public sealed partial class SpotLight3D : Component3D
{
    internal SpotLight3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiSpotLight3D ReadData()
    {
        FfiSpotLight3D data;
        ThrowIfFailed(NativeMethods.acacia_spot_light3d_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiSpotLight3D data)
    {
        Light3DException.ThrowIfFailed(
            NativeMethods.acacia_spot_light3d_set(Entity, (nint)(&data)),
            "Native SpotLight3D call failed"
        );
    }

    /// <summary>Light color, encoded in sRGB; the alpha is ignored.</summary>
    public Color Color
    {
        get
        {
            unsafe
            {
                FfiSpotLight3D data = ReadData();
                return new Color(data.ColorR, data.ColorG, data.ColorB);
            }
        }
        set
        {
            unsafe
            {
                FfiSpotLight3D data = ReadData();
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
                FfiSpotLight3D data = ReadData();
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
                FfiSpotLight3D data = ReadData();
                data.Range = value;
                WriteData(data);
            }
        }
    }

    /// <summary>Half-angle in radians from the light's axis of the cone of full intensity, from 0 to PI/2.</summary>
    public float InnerAngle
    {
        get
        {
            unsafe
            {
                return ReadData().InnerAngle;
            }
        }
        set
        {
            unsafe
            {
                FfiSpotLight3D data = ReadData();
                data.InnerAngle = value;
                WriteData(data);
            }
        }
    }

    /// <summary>Half-angle in radians from the light's axis at which the light fades to zero, from 0 to PI/2.</summary>
    public float OuterAngle
    {
        get
        {
            unsafe
            {
                return ReadData().OuterAngle;
            }
        }
        set
        {
            unsafe
            {
                FfiSpotLight3D data = ReadData();
                data.OuterAngle = value;
                WriteData(data);
            }
        }
    }

    /// <summary>
    /// Whether this spot light casts shadows. Up to 16 spot lights cast shadows
    /// simultaneously; spot lights past the limit stay lit without a shadow.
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
                FfiSpotLight3D data = ReadData();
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
                FfiSpotLight3D data = ReadData();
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
                FfiSpotLight3D data = ReadData();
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
                FfiSpotLight3D data = ReadData();
                data.SourceRadius = value;
                WriteData(data);
            }
        }
    }

    /// <summary>
    /// Projected cone cookie texture; <see cref="TextureRef.Empty"/> means no cookie.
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
            throw new InvalidOperationException(NativeErrors.Describe("Native SpotLight3D call failed", status));
    }
}
