using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Physically based material using a metallic-roughness workflow.
/// </summary>
[AssetCatalogType("acacia.material.pbrmaterial")]
public sealed class PbrMaterial : Material
{
    /// <summary>Wrap an existing PBR material by its lo/hi UUID halves.</summary>
    internal PbrMaterial(ulong idLo, ulong idHi) : base(idLo, idHi) { }

    /// <summary>Create a new PBR material with default white color, metallic 0, and roughness 0.5.</summary>
    public PbrMaterial() : this(GuidToLoHi(Guid.NewGuid()))
    {
        ThrowIfFailed(NativeMethods.acacia_material_create_pbr(IdLo, IdHi, 1f, 1f, 1f, 1f, 0f, 0.5f));
    }

    /// <summary>Create a new PBR material with the given base color and PBR parameters.</summary>
    public PbrMaterial(Color baseColor, float metallic = 0f, float roughness = 0.5f)
        : this(GuidToLoHi(Guid.NewGuid()))
    {
        ThrowIfFailed(NativeMethods.acacia_material_create_pbr(
            IdLo,
            IdHi,
            baseColor.R,
            baseColor.G,
            baseColor.B,
            baseColor.A,
            metallic,
            roughness));
    }

    private PbrMaterial((ulong lo, ulong hi) id) : base(id.lo, id.hi) { }

    /// <summary>Metallic factor, where 0 is dielectric and 1 is metal.</summary>
    public float Metallic
    {
        get
        {
            unsafe
            {
                float metallic;
                ThrowIfFailed(NativeMethods.acacia_material_get_metallic(IdLo, IdHi, (nint)(&metallic)));
                return metallic;
            }
        }
        set => ThrowIfFailed(NativeMethods.acacia_material_set_metallic(IdLo, IdHi, value));
    }

    /// <summary>Surface roughness factor, where 0 is mirror-smooth and 1 is fully rough.</summary>
    public float Roughness
    {
        get
        {
            unsafe
            {
                float roughness;
                ThrowIfFailed(NativeMethods.acacia_material_get_roughness(IdLo, IdHi, (nint)(&roughness)));
                return roughness;
            }
        }
        set => ThrowIfFailed(NativeMethods.acacia_material_set_roughness(IdLo, IdHi, value));
    }

    /// <summary>Emissive RGB color. HDR values are allowed.</summary>
    public Vector3 EmissiveColor
    {
        get
        {
            unsafe
            {
                float r, g, b;
                ThrowIfFailed(NativeMethods.acacia_material_get_emissive(
                    IdLo,
                    IdHi,
                    (nint)(&r),
                    (nint)(&g),
                    (nint)(&b)));
                return new Vector3(r, g, b);
            }
        }
        set => ThrowIfFailed(NativeMethods.acacia_material_set_emissive(IdLo, IdHi, value.X, value.Y, value.Z));
    }

    /// <summary>Normal map strength. A value of 1 uses the texture as authored.</summary>
    public float NormalScale
    {
        get => ReadScalar(PbrScalarSlot.NormalScale);
        set => WriteScalar(PbrScalarSlot.NormalScale, value);
    }

    /// <summary>Occlusion texture strength. A value of 1 applies the texture fully.</summary>
    public float OcclusionStrength
    {
        get => ReadScalar(PbrScalarSlot.OcclusionStrength);
        set => WriteScalar(PbrScalarSlot.OcclusionStrength, value);
    }

    /// <summary>Multiplier applied to emissive color and emissive texture output.</summary>
    public float EmissiveStrength
    {
        get => ReadScalar(PbrScalarSlot.EmissiveStrength);
        set => WriteScalar(PbrScalarSlot.EmissiveStrength, value);
    }

    /// <summary>Normal map texture asset.</summary>
    public AssetRef<TextureAsset> NormalTextureAsset
    {
        get => ReadTextureAsset(PbrTextureSlot.Normal);
        set => WriteTextureAsset(PbrTextureSlot.Normal, value);
    }

    /// <summary>Metallic-roughness texture asset.</summary>
    public AssetRef<TextureAsset> MetallicRoughnessTextureAsset
    {
        get => ReadTextureAsset(PbrTextureSlot.MetallicRoughness);
        set => WriteTextureAsset(PbrTextureSlot.MetallicRoughness, value);
    }

    /// <summary>Occlusion texture asset.</summary>
    public AssetRef<TextureAsset> OcclusionTextureAsset
    {
        get => ReadTextureAsset(PbrTextureSlot.Occlusion);
        set => WriteTextureAsset(PbrTextureSlot.Occlusion, value);
    }

    /// <summary>Emissive texture asset.</summary>
    public AssetRef<TextureAsset> EmissiveTextureAsset
    {
        get => ReadTextureAsset(PbrTextureSlot.Emissive);
        set => WriteTextureAsset(PbrTextureSlot.Emissive, value);
    }

    private enum PbrTextureSlot
    {
        Normal,
        MetallicRoughness,
        Occlusion,
        Emissive,
    }

    private enum PbrScalarSlot
    {
        NormalScale,
        OcclusionStrength,
        EmissiveStrength,
    }

    private AssetRef<TextureAsset> ReadTextureAsset(PbrTextureSlot slot)
    {
        unsafe
        {
            byte* assetId = stackalloc byte[16];
            StatusCode status = slot switch
            {
                PbrTextureSlot.Normal => NativeMethods.acacia_material_get_normal_texture(IdLo, IdHi, (nint)assetId),
                PbrTextureSlot.MetallicRoughness => NativeMethods.acacia_material_get_metallic_roughness_texture(IdLo, IdHi, (nint)assetId),
                PbrTextureSlot.Occlusion => NativeMethods.acacia_material_get_occlusion_texture(IdLo, IdHi, (nint)assetId),
                PbrTextureSlot.Emissive => NativeMethods.acacia_material_get_emissive_texture(IdLo, IdHi, (nint)assetId),
                _ => StatusCode.InvalidArgument,
            };
            ThrowIfFailed(status);
            return AssetRef<TextureAsset>.From(AssetId.From(UuidConvert.FromBigEndian(assetId)));
        }
    }

    private void WriteTextureAsset(PbrTextureSlot slot, AssetRef<TextureAsset> texture)
    {
        unsafe
        {
            byte* assetId = stackalloc byte[16];
            UuidConvert.ToBigEndian(texture.Id.Value, assetId);
            StatusCode status = slot switch
            {
                PbrTextureSlot.Normal => NativeMethods.acacia_material_set_normal_texture(IdLo, IdHi, (nint)assetId),
                PbrTextureSlot.MetallicRoughness => NativeMethods.acacia_material_set_metallic_roughness_texture(IdLo, IdHi, (nint)assetId),
                PbrTextureSlot.Occlusion => NativeMethods.acacia_material_set_occlusion_texture(IdLo, IdHi, (nint)assetId),
                PbrTextureSlot.Emissive => NativeMethods.acacia_material_set_emissive_texture(IdLo, IdHi, (nint)assetId),
                _ => StatusCode.InvalidArgument,
            };
            ThrowIfFailed(status);
        }
    }

    private float ReadScalar(PbrScalarSlot slot)
    {
        unsafe
        {
            float value = 0f;
            StatusCode status = slot switch
            {
                PbrScalarSlot.NormalScale => NativeMethods.acacia_material_get_normal_scale(IdLo, IdHi, (nint)(&value)),
                PbrScalarSlot.OcclusionStrength => NativeMethods.acacia_material_get_occlusion_strength(IdLo, IdHi, (nint)(&value)),
                PbrScalarSlot.EmissiveStrength => NativeMethods.acacia_material_get_emissive_strength(IdLo, IdHi, (nint)(&value)),
                _ => StatusCode.InvalidArgument,
            };
            ThrowIfFailed(status);
            return value;
        }
    }

    private void WriteScalar(PbrScalarSlot slot, float value)
    {
        StatusCode status = slot switch
        {
            PbrScalarSlot.NormalScale => NativeMethods.acacia_material_set_normal_scale(IdLo, IdHi, value),
            PbrScalarSlot.OcclusionStrength => NativeMethods.acacia_material_set_occlusion_strength(IdLo, IdHi, value),
            PbrScalarSlot.EmissiveStrength => NativeMethods.acacia_material_set_emissive_strength(IdLo, IdHi, value),
            _ => StatusCode.InvalidArgument,
        };
        ThrowIfFailed(status);
    }
}
