#nullable enable

using Acacia.Engine.Mathematics;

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
        ThrowIfFailed(NativeMethods.acacia_point_light3d_set(Entity, (nint)(&data)));
    }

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
            RuntimeReferenceGuards.RequireFiniteUnitColor(
                new System.Numerics.Vector4(value.R, value.G, value.B, value.A),
                nameof(value)
            );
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
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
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
            value = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                FfiPointLight3D data = ReadData();
                data.Range = value;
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
                FfiPointLight3D data = ReadData();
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
                FfiPointLight3D data = ReadData();
                data.SourceRadius = value;
                WriteData(data);
            }
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native PointLight3D call failed", status));
    }
}
