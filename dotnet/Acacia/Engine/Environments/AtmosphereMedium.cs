#nullable enable

using System.Numerics;

namespace Acacia.Engine.Environments;

/// <summary>
/// The gases an atmosphere is made of and how they thin with altitude, in
/// kilometres and per kilometre. An unset medium is the Earth's.
/// </summary>
public struct AtmosphereMedium : IEquatable<AtmosphereMedium>
{
    private static FfiAtmosphereMedium? s_earth;

    private FfiAtmosphereMedium? _data;

    internal AtmosphereMedium(FfiAtmosphereMedium data)
    {
        _data = data;
    }

    public static AtmosphereMedium Earth => default;

    private readonly FfiAtmosphereMedium Data => _data ?? (s_earth ??= ReadEarth());

    private static unsafe FfiAtmosphereMedium ReadEarth()
    {
        FfiAtmosphereMedium data;
        Check(NativeMethods.acacia_environment_medium_earth((nint)(&data)));
        return data;
    }

    public float BottomRadius
    {
        readonly get => Data.BottomRadius;
        set => _data = Data with { BottomRadius = value };
    }

    public float TopRadius
    {
        readonly get => Data.TopRadius;
        set => _data = Data with { TopRadius = value };
    }

    public Vector3 RayleighScattering
    {
        readonly get => ToVector(Data.RayleighScattering);
        set => _data = Data with { RayleighScattering = ToFfi(value) };
    }

    public float RayleighScaleHeight
    {
        readonly get => Data.RayleighScaleHeight;
        set => _data = Data with { RayleighScaleHeight = value };
    }

    public Vector3 MieScattering
    {
        readonly get => ToVector(Data.MieScattering);
        set => _data = Data with { MieScattering = ToFfi(value) };
    }

    public Vector3 MieAbsorption
    {
        readonly get => ToVector(Data.MieAbsorption);
        set => _data = Data with { MieAbsorption = ToFfi(value) };
    }

    public float MieScaleHeight
    {
        readonly get => Data.MieScaleHeight;
        set => _data = Data with { MieScaleHeight = value };
    }

    public float MieAnisotropy
    {
        readonly get => Data.MieAnisotropy;
        set => _data = Data with { MieAnisotropy = value };
    }

    public Vector3 OzoneAbsorption
    {
        readonly get => ToVector(Data.OzoneAbsorption);
        set => _data = Data with { OzoneAbsorption = ToFfi(value) };
    }

    public float OzonePeakAltitude
    {
        readonly get => Data.OzonePeakAltitude;
        set => _data = Data with { OzonePeakAltitude = value };
    }

    public float OzoneWidth
    {
        readonly get => Data.OzoneWidth;
        set => _data = Data with { OzoneWidth = value };
    }

    public Vector3 GroundAlbedo
    {
        readonly get => ToVector(Data.GroundAlbedo);
        set => _data = Data with { GroundAlbedo = ToFfi(value) };
    }

    public readonly unsafe float Thickness()
    {
        var data = Data;
        float result;
        Check(NativeMethods.acacia_environment_medium_thickness((nint)(&data), (nint)(&result)));
        return result;
    }

    public readonly unsafe float RayleighDensity(float altitude)
    {
        var data = Data;
        float result;
        Check(NativeMethods.acacia_environment_medium_rayleigh_density((nint)(&data), altitude, (nint)(&result)));
        return result;
    }

    public readonly unsafe float MieDensity(float altitude)
    {
        var data = Data;
        float result;
        Check(NativeMethods.acacia_environment_medium_mie_density((nint)(&data), altitude, (nint)(&result)));
        return result;
    }

    public readonly unsafe float OzoneDensity(float altitude)
    {
        var data = Data;
        float result;
        Check(NativeMethods.acacia_environment_medium_ozone_density((nint)(&data), altitude, (nint)(&result)));
        return result;
    }

    public readonly unsafe MediumSample Sample(float altitude)
    {
        var data = Data;
        FfiMediumSample result;
        Check(NativeMethods.acacia_environment_medium_sample((nint)(&data), altitude, (nint)(&result)));
        return new MediumSample(
            ToVector(result.RayleighScattering),
            ToVector(result.MieScattering),
            ToVector(result.Extinction)
        );
    }

    public readonly unsafe bool RayHitsGround(float r, float mu)
    {
        var data = Data;
        byte result;
        Check(NativeMethods.acacia_environment_medium_ray_hits_ground((nint)(&data), r, mu, (nint)(&result)));
        return result != 0;
    }

    public readonly unsafe float DistanceToTop(float r, float mu)
    {
        var data = Data;
        float result;
        Check(NativeMethods.acacia_environment_medium_distance_to_top((nint)(&data), r, mu, (nint)(&result)));
        return result;
    }

    public readonly unsafe float DistanceToGround(float r, float mu)
    {
        var data = Data;
        float result;
        Check(NativeMethods.acacia_environment_medium_distance_to_ground((nint)(&data), r, mu, (nint)(&result)));
        return result;
    }

    public readonly unsafe Vector3 OpticalDepth(float r, float mu, float distance)
    {
        var data = Data;
        Vec3 result;
        Check(NativeMethods.acacia_environment_medium_optical_depth((nint)(&data), r, mu, distance, (nint)(&result)));
        return ToVector(result);
    }

    public readonly unsafe Vector3 Transmittance(float r, float mu, float distance)
    {
        var data = Data;
        Vec3 result;
        Check(NativeMethods.acacia_environment_medium_transmittance((nint)(&data), r, mu, distance, (nint)(&result)));
        return ToVector(result);
    }

    public readonly unsafe Vector3 TransmittanceToTop(float r, float mu)
    {
        var data = Data;
        Vec3 result;
        Check(NativeMethods.acacia_environment_medium_transmittance_to_top((nint)(&data), r, mu, (nint)(&result)));
        return ToVector(result);
    }

    public static float RayleighPhase(float cosine) => NativeMethods.acacia_environment_rayleigh_phase(cosine);

    public static float MiePhase(float cosine, float asymmetry) =>
        NativeMethods.acacia_environment_mie_phase(cosine, asymmetry);

    public readonly bool Equals(AtmosphereMedium other) => Data.Equals(other.Data);

    public override readonly bool Equals(object? obj) => obj is AtmosphereMedium other && Equals(other);

    public override readonly int GetHashCode() => Data.GetHashCode();

    public static bool operator ==(AtmosphereMedium left, AtmosphereMedium right) => left.Equals(right);

    public static bool operator !=(AtmosphereMedium left, AtmosphereMedium right) => !left.Equals(right);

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
