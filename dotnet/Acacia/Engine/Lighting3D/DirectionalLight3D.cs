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
                FfiDirectionalLight3D data = ReadData();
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

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native DirectionalLight3D call failed", status));
    }
}
