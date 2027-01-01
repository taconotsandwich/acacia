#nullable enable
namespace Acacia.Engine.Environments;

/// <summary>A homogeneous fog medium. Scattering and absorption are per metre at unit density.</summary>
public sealed partial class VolumetricFog : Component3D
{
    internal VolumetricFog(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiVolumetricFog ReadData()
    {
        FfiVolumetricFog data;
        ThrowIfFailed(NativeMethods.acacia_environment_fog_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiVolumetricFog data) =>
        NativeErrors.ThrowIfRefused(
            NativeMethods.acacia_environment_fog_set(Entity, (nint)(&data)),
            "VolumetricFog refused the value"
        );

    public float Density
    {
        get => ReadData().Density;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            var data = ReadData();
            data.Density = value;
            WriteData(data);
        }
    }
    public float Scattering
    {
        get => ReadData().Scattering;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            var data = ReadData();
            data.Scattering = value;
            WriteData(data);
        }
    }
    public float Absorption
    {
        get => ReadData().Absorption;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            var data = ReadData();
            data.Absorption = value;
            WriteData(data);
        }
    }

    /// <summary>HG asymmetry from -0.99 to 0.99; zero is isotropic.</summary>
    public float Anisotropy
    {
        get => ReadData().Anisotropy;
        set
        {
            value = RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            if (value < -0.99f || value > 0.99f)
                throw new ArgumentOutOfRangeException(nameof(value));
            var data = ReadData();
            data.Anisotropy = value;
            WriteData(data);
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native VolumetricFog call failed", status));
    }
}
