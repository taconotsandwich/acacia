#nullable enable
using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Environments;

/// <summary>A procedural cloud layer. Distances are metres; wind is world X/Z metres per second.</summary>
public sealed partial class VolumetricClouds : Component3D
{
    internal VolumetricClouds(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiVolumetricClouds ReadData()
    {
        FfiVolumetricClouds data;
        ThrowIfFailed(NativeMethods.acacia_environment_clouds_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiVolumetricClouds data) =>
        NativeErrors.ThrowIfRefused(
            NativeMethods.acacia_environment_clouds_set(Entity, (nint)(&data)),
            "VolumetricClouds refused the value"
        );

    public float BottomAltitude
    {
        get => ReadData().BottomAltitude;
        set
        {
            value = RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            var data = ReadData();
            data.BottomAltitude = value;
            WriteData(data);
        }
    }

    public float Thickness
    {
        get => ReadData().Thickness;
        set
        {
            value = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            var data = ReadData();
            data.Thickness = value;
            WriteData(data);
        }
    }

    public float Coverage
    {
        get => ReadData().Coverage;
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            var data = ReadData();
            data.Coverage = value;
            WriteData(data);
        }
    }

    /// <summary>Shape from stratus (zero) to cumulus (one).</summary>
    public float CloudType
    {
        get => ReadData().CloudType;
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            var data = ReadData();
            data.CloudType = value;
            WriteData(data);
        }
    }

    /// <summary>Extinction at unit density, per metre.</summary>
    public float Extinction
    {
        get => ReadData().Extinction;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            var data = ReadData();
            data.Extinction = value;
            WriteData(data);
        }
    }

    public float ScatteringAlbedo
    {
        get => ReadData().ScatteringAlbedo;
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            var data = ReadData();
            data.ScatteringAlbedo = value;
            WriteData(data);
        }
    }

    public Vector2 Wind
    {
        get
        {
            var data = ReadData();
            return new(data.Wind.X, data.Wind.Y);
        }
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            var data = ReadData();
            data.Wind = new Vec2 { X = value.X, Y = value.Y };
            WriteData(data);
        }
    }

    /// <summary>Optional weather texture: coverage in red, cloud type in green.</summary>
    public AssetRef<TextureAsset> WeatherMap
    {
        get
        {
            Guid id = ReadData().WeatherMap.ToGuid();
            return id == Guid.Empty ? AssetRef<TextureAsset>.Empty : AssetRef<TextureAsset>.From(id);
        }
        set
        {
            var data = ReadData();
            data.WeatherMap = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    public bool CastsShadows
    {
        get => ReadData().CastsShadows != 0;
        set
        {
            var data = ReadData();
            data.CastsShadows = value ? 1u : 0u;
            WriteData(data);
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native VolumetricClouds call failed", status));
    }
}
