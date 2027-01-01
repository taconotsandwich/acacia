#nullable enable
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Environments;

/// <summary>
/// A sky drawn from a cubemap: six face textures and the luminance they stand for. The
/// faces are square and match one another in size and format. A sky with any face unset
/// has no cubemap yet and draws nothing. One per scene: when several are enabled, the
/// renderer draws the one on the lowest entity.
/// </summary>
public sealed partial class SkyCubemap : Component3D
{
    internal SkyCubemap(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private unsafe FfiSkyCubemap ReadData()
    {
        FfiSkyCubemap data;
        ThrowIfFailed(NativeMethods.acacia_environment_sky_cubemap_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiSkyCubemap data)
    {
        NativeErrors.ThrowIfRefused(
            NativeMethods.acacia_environment_sky_cubemap_set(Entity, (nint)(&data)),
            "SkyCubemap refused the value"
        );
    }

    /// <summary>The face seen looking along +X.</summary>
    public AssetRef<TextureAsset> PositiveX
    {
        get => ToAsset(ReadData().PositiveX);
        set
        {
            FfiSkyCubemap data = ReadData();
            data.PositiveX = ToFfi(value);
            WriteData(data);
        }
    }

    /// <summary>The face seen looking along -X.</summary>
    public AssetRef<TextureAsset> NegativeX
    {
        get => ToAsset(ReadData().NegativeX);
        set
        {
            FfiSkyCubemap data = ReadData();
            data.NegativeX = ToFfi(value);
            WriteData(data);
        }
    }

    /// <summary>The face seen looking along +Y, up.</summary>
    public AssetRef<TextureAsset> PositiveY
    {
        get => ToAsset(ReadData().PositiveY);
        set
        {
            FfiSkyCubemap data = ReadData();
            data.PositiveY = ToFfi(value);
            WriteData(data);
        }
    }

    /// <summary>The face seen looking along -Y, down.</summary>
    public AssetRef<TextureAsset> NegativeY
    {
        get => ToAsset(ReadData().NegativeY);
        set
        {
            FfiSkyCubemap data = ReadData();
            data.NegativeY = ToFfi(value);
            WriteData(data);
        }
    }

    /// <summary>The face seen looking along +Z.</summary>
    public AssetRef<TextureAsset> PositiveZ
    {
        get => ToAsset(ReadData().PositiveZ);
        set
        {
            FfiSkyCubemap data = ReadData();
            data.PositiveZ = ToFfi(value);
            WriteData(data);
        }
    }

    /// <summary>The face seen looking along -Z.</summary>
    public AssetRef<TextureAsset> NegativeZ
    {
        get => ToAsset(ReadData().NegativeZ);
        set
        {
            FfiSkyCubemap data = ReadData();
            data.NegativeZ = ToFfi(value);
            WriteData(data);
        }
    }

    /// <summary>Luminance of a face texel of one, in cd/m².</summary>
    public float Luminance
    {
        get => ReadData().Luminance;
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            FfiSkyCubemap data = ReadData();
            data.Luminance = value;
            WriteData(data);
        }
    }

    /// <summary>Turn of the sky about the world's Y axis, in radians.</summary>
    public float Rotation
    {
        get => ReadData().Rotation;
        set
        {
            value = RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            var data = ReadData();
            data.Rotation = value;
            WriteData(data);
        }
    }

    private static AssetRef<TextureAsset> ToAsset(FfiAssetRef face)
    {
        Guid id = face.ToGuid();
        return id == Guid.Empty ? AssetRef<TextureAsset>.Empty : AssetRef<TextureAsset>.From(id);
    }

    private static FfiAssetRef ToFfi(AssetRef<TextureAsset> face) => FfiAssetRef.FromGuid(face.Id.Value);

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native SkyCubemap call failed", status));
    }
}
