#nullable enable

using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Lighting3D;

/// <summary>A spot light that emits light in a cone from a single point.</summary>
public sealed partial class SpotLight : Component3D
{
    internal SpotLight(Entity entity)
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
        ThrowIfFailed(NativeMethods.acacia_spot_light3d_set(Entity, (nint)(&data)));
    }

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
            RuntimeReferenceGuards.RequireFiniteUnitColor(
                new System.Numerics.Vector4(value.R, value.G, value.B, value.A),
                nameof(value)
            );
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
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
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
            value = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                FfiSpotLight3D data = ReadData();
                data.Range = value;
                WriteData(data);
            }
        }
    }

    /// <summary>Inner cone angle in radians (full intensity within this cone).</summary>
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
            value = RequireSpotAngle(value, nameof(value));
            unsafe
            {
                FfiSpotLight3D data = ReadData();
                if (value > data.OuterAngle)
                    throw new ArgumentOutOfRangeException(nameof(value), "Inner angle cannot exceed outer angle.");
                data.InnerAngle = value;
                WriteData(data);
            }
        }
    }

    /// <summary>Outer cone angle in radians (light fades to zero at this cone).</summary>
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
            value = RequireSpotAngle(value, nameof(value));
            unsafe
            {
                FfiSpotLight3D data = ReadData();
                if (value < data.InnerAngle)
                    throw new ArgumentOutOfRangeException(
                        nameof(value),
                        "Outer angle cannot be smaller than inner angle."
                    );
                data.OuterAngle = value;
                WriteData(data);
            }
        }
    }

    private static float RequireSpotAngle(float value, string paramName)
    {
        if (!float.IsFinite(value) || value < 0f || value > MathF.PI)
            throw new ArgumentOutOfRangeException(
                paramName,
                value,
                "Spot light angles must be finite values between 0 and PI radians."
            );
        return value;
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
                FfiSpotLight3D data = ReadData();
                data.ShadowResolution = value;
                WriteData(data);
            }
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
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiSpotLight3D data = ReadData();
                data.SourceRadius = value;
                WriteData(data);
            }
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native SpotLight call failed", status));
    }
}
