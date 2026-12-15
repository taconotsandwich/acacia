using System.Numerics;

namespace Acacia.Engine.Environments;

public sealed class AtmosphereMedium
{
    private FfiAtmosphereMedium _data;

    internal AtmosphereMedium(FfiAtmosphereMedium data)
    {
        _data = data;
    }

    public unsafe AtmosphereMedium()
    {
        FfiAtmosphereMedium data;
        Check(NativeMethods.acacia_environment_medium_earth((nint)(&data)));
        _data = data;
    }

    public static AtmosphereMedium Earth => new();

    public float BottomRadius
    {
        get => _data.BottomRadius;
        set => _data.BottomRadius = value;
    }

    public float TopRadius
    {
        get => _data.TopRadius;
        set => _data.TopRadius = value;
    }

    public Vector3 RayleighScattering
    {
        get => ToVector(_data.RayleighScattering);
        set => _data.RayleighScattering = ToFfi(value);
    }

    public float RayleighScaleHeight
    {
        get => _data.RayleighScaleHeight;
        set => _data.RayleighScaleHeight = value;
    }

    public Vector3 MieScattering
    {
        get => ToVector(_data.MieScattering);
        set => _data.MieScattering = ToFfi(value);
    }

    public Vector3 MieAbsorption
    {
        get => ToVector(_data.MieAbsorption);
        set => _data.MieAbsorption = ToFfi(value);
    }

    public float MieScaleHeight
    {
        get => _data.MieScaleHeight;
        set => _data.MieScaleHeight = value;
    }

    public float MieAnisotropy
    {
        get => _data.MieAnisotropy;
        set => _data.MieAnisotropy = value;
    }

    public Vector3 OzoneAbsorption
    {
        get => ToVector(_data.OzoneAbsorption);
        set => _data.OzoneAbsorption = ToFfi(value);
    }

    public float OzonePeakAltitude
    {
        get => _data.OzonePeakAltitude;
        set => _data.OzonePeakAltitude = value;
    }

    public float OzoneWidth
    {
        get => _data.OzoneWidth;
        set => _data.OzoneWidth = value;
    }

    public Vector3 GroundAlbedo
    {
        get => ToVector(_data.GroundAlbedo);
        set => _data.GroundAlbedo = ToFfi(value);
    }

    public unsafe float Thickness()
    {
        var data = _data;
        float result;
        Check(NativeMethods.acacia_environment_medium_thickness((nint)(&data), (nint)(&result)));
        return result;
    }

    public unsafe float RayleighDensity(float altitude)
    {
        var data = _data;
        float result;
        Check(NativeMethods.acacia_environment_medium_rayleigh_density((nint)(&data), altitude, (nint)(&result)));
        return result;
    }

    public unsafe float MieDensity(float altitude)
    {
        var data = _data;
        float result;
        Check(NativeMethods.acacia_environment_medium_mie_density((nint)(&data), altitude, (nint)(&result)));
        return result;
    }

    public unsafe float OzoneDensity(float altitude)
    {
        var data = _data;
        float result;
        Check(NativeMethods.acacia_environment_medium_ozone_density((nint)(&data), altitude, (nint)(&result)));
        return result;
    }

    public unsafe MediumSample Sample(float altitude)
    {
        var data = _data;
        FfiMediumSample result;
        Check(NativeMethods.acacia_environment_medium_sample((nint)(&data), altitude, (nint)(&result)));
        return new MediumSample(
            ToVector(result.RayleighScattering),
            ToVector(result.MieScattering),
            ToVector(result.Extinction)
        );
    }

    public unsafe bool RayHitsGround(float r, float mu)
    {
        var data = _data;
        byte result;
        Check(NativeMethods.acacia_environment_medium_ray_hits_ground((nint)(&data), r, mu, (nint)(&result)));
        return result != 0;
    }

    public unsafe float DistanceToTop(float r, float mu)
    {
        var data = _data;
        float result;
        Check(NativeMethods.acacia_environment_medium_distance_to_top((nint)(&data), r, mu, (nint)(&result)));
        return result;
    }

    public unsafe float DistanceToGround(float r, float mu)
    {
        var data = _data;
        float result;
        Check(NativeMethods.acacia_environment_medium_distance_to_ground((nint)(&data), r, mu, (nint)(&result)));
        return result;
    }

    public unsafe Vector3 OpticalDepth(float r, float mu, float distance)
    {
        var data = _data;
        Vec3 result;
        Check(NativeMethods.acacia_environment_medium_optical_depth((nint)(&data), r, mu, distance, (nint)(&result)));
        return ToVector(result);
    }

    public unsafe Vector3 Transmittance(float r, float mu, float distance)
    {
        var data = _data;
        Vec3 result;
        Check(NativeMethods.acacia_environment_medium_transmittance((nint)(&data), r, mu, distance, (nint)(&result)));
        return ToVector(result);
    }

    public unsafe Vector3 TransmittanceToTop(float r, float mu)
    {
        var data = _data;
        Vec3 result;
        Check(NativeMethods.acacia_environment_medium_transmittance_to_top((nint)(&data), r, mu, (nint)(&result)));
        return ToVector(result);
    }

    public static float RayleighPhase(float cosine) => NativeMethods.acacia_environment_rayleigh_phase(cosine);

    public static float MiePhase(float cosine, float asymmetry) =>
        NativeMethods.acacia_environment_mie_phase(cosine, asymmetry);

    private static Vector3 ToVector(Vec3 value) => new(value.X, value.Y, value.Z);

    private static Vec3 ToFfi(Vector3 value) =>
        new()
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };

    internal static void Check(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native atmosphere query failed", status));
    }
}
