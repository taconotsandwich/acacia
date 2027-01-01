#nullable enable

using System.Numerics;

namespace Acacia.Engine.Environments;

/// <summary>
/// The planet's atmosphere a scene sits in. The sky, the aerial perspective and the
/// sunlight that reaches the ground all follow from it. The defaults are Earth's clear
/// sky. Heights are kilometres and coefficients are per kilometre, except
/// <see cref="SeaLevel"/>, which is in scene metres.
/// </summary>
public sealed partial class Atmosphere : Component3D
{
    internal Atmosphere(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    public unsafe AtmosphereMedium Medium
    {
        get
        {
            var data = ReadData();
            FfiAtmosphereMedium medium;
            AtmosphereMedium.Check(NativeMethods.acacia_environment_atmosphere_medium((nint)(&data), (nint)(&medium)));
            return new AtmosphereMedium(medium);
        }
    }

    public float Altitude(float worldY) => (float)(((double)worldY - SeaLevel) * 1e-3);

    private unsafe FfiAtmosphere ReadData()
    {
        FfiAtmosphere data;
        ThrowIfFailed(NativeMethods.acacia_environment_atmosphere_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiAtmosphere data)
    {
        NativeErrors.ThrowIfRefused(
            NativeMethods.acacia_environment_atmosphere_set(Entity, (nint)(&data)),
            "Atmosphere refused the value"
        );
    }

    /// <summary>World Y of the planet's surface, in metres.</summary>
    public float SeaLevel
    {
        get => ReadData().SeaLevel;
        set
        {
            value = RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            FfiAtmosphere data = ReadData();
            data.SeaLevel = value;
            WriteData(data);
        }
    }

    /// <summary>Radius of the planet, in kilometres.</summary>
    public float PlanetRadius
    {
        get => ReadData().PlanetRadius;
        set
        {
            value = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            FfiAtmosphere data = ReadData();
            data.PlanetRadius = value;
            WriteData(data);
        }
    }

    /// <summary>Height of the atmosphere above the surface, in kilometres.</summary>
    public float Thickness
    {
        get => ReadData().Thickness;
        set
        {
            value = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            FfiAtmosphere data = ReadData();
            data.Thickness = value;
            WriteData(data);
        }
    }

    /// <summary>Molecular scattering at the surface, per kilometre, for red, green and blue.</summary>
    public Vector3 Rayleigh
    {
        get => ToVector3(ReadData().Rayleigh);
        set
        {
            RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiAtmosphere data = ReadData();
            data.Rayleigh = ToVec3(value);
            WriteData(data);
        }
    }

    /// <summary>Aerosol scattering at the surface at a <see cref="Haze"/> of 1, per kilometre.</summary>
    public Vector3 Mie
    {
        get => ToVector3(ReadData().Mie);
        set
        {
            RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiAtmosphere data = ReadData();
            data.Mie = ToVec3(value);
            WriteData(data);
        }
    }

    /// <summary>Ozone absorption at the layer's peak, 25 km up, per kilometre.</summary>
    public Vector3 Ozone
    {
        get => ToVector3(ReadData().Ozone);
        set
        {
            RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiAtmosphere data = ReadData();
            data.Ozone = ToVec3(value);
            WriteData(data);
        }
    }

    /// <summary>Multiplier on the aerosol density: 0 is perfectly clean air, 1 is Earth's clear sky.</summary>
    public float Haze
    {
        get => ReadData().Haze;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiAtmosphere data = ReadData();
            data.Haze = value;
            WriteData(data);
        }
    }

    /// <summary>Diffuse reflectance of the ground under the atmosphere, each channel in [0, 1].</summary>
    public Vector3 GroundAlbedo
    {
        get => ToVector3(ReadData().GroundAlbedo);
        set
        {
            RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            FfiAtmosphere data = ReadData();
            data.GroundAlbedo = ToVec3(value);
            WriteData(data);
        }
    }

    private static Vector3 ToVector3(Vec3 value) => new(value.X, value.Y, value.Z);

    private static Vec3 ToVec3(Vector3 value) =>
        new()
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native Atmosphere call failed", status));
    }
}
