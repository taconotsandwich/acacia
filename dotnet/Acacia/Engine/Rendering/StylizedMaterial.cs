using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Stylized toon material for anime and illustrative 3D assets.
/// </summary>
[AssetCatalogType("acacia.material.stylizedmaterial")]
public sealed class StylizedMaterial : Material
{
    internal StylizedMaterial(ulong idLo, ulong idHi) : base(idLo, idHi) { }

    public StylizedMaterial() : this(GuidToLoHi(Guid.NewGuid()))
    {
        ThrowIfFailed(NativeMethods.acacia_material_create_stylized(IdLo, IdHi, 1f, 1f, 1f, 1f));
    }

    public StylizedMaterial(Color baseColor) : this(GuidToLoHi(Guid.NewGuid()))
    {
        ThrowIfFailed(NativeMethods.acacia_material_create_stylized(
            IdLo,
            IdHi,
            baseColor.R,
            baseColor.G,
            baseColor.B,
            baseColor.A));
    }

    private StylizedMaterial((ulong lo, ulong hi) id) : base(id.lo, id.hi) { }

    public Color ShadeColor
    {
        get => ReadColor(StylizedColorSlot.Shade);
        set => WriteColor(StylizedColorSlot.Shade, value);
    }

    public Color RimColor
    {
        get => ReadColor(StylizedColorSlot.Rim);
        set => WriteColor(StylizedColorSlot.Rim, value);
    }

    public Color OutlineColor
    {
        get => ReadColor(StylizedColorSlot.Outline);
        set => WriteColor(StylizedColorSlot.Outline, value);
    }

    public AssetRef<TextureAsset> NormalTextureAsset
    {
        get => ReadTextureAsset(StylizedTextureSlot.Normal);
        set => WriteTextureAsset(StylizedTextureSlot.Normal, value);
    }

    public AssetRef<TextureAsset> ShadeTextureAsset
    {
        get => ReadTextureAsset(StylizedTextureSlot.Shade);
        set => WriteTextureAsset(StylizedTextureSlot.Shade, value);
    }

    public AssetRef<TextureAsset> ShadeMaskTextureAsset
    {
        get => ReadTextureAsset(StylizedTextureSlot.ShadeMask);
        set => WriteTextureAsset(StylizedTextureSlot.ShadeMask, value);
    }

    public AssetRef<TextureAsset> MatcapTextureAsset
    {
        get => ReadTextureAsset(StylizedTextureSlot.Matcap);
        set => WriteTextureAsset(StylizedTextureSlot.Matcap, value);
    }

    public AssetRef<TextureAsset> MatcapMaskTextureAsset
    {
        get => ReadTextureAsset(StylizedTextureSlot.MatcapMask);
        set => WriteTextureAsset(StylizedTextureSlot.MatcapMask, value);
    }

    public AssetRef<TextureAsset> RimMaskTextureAsset
    {
        get => ReadTextureAsset(StylizedTextureSlot.RimMask);
        set => WriteTextureAsset(StylizedTextureSlot.RimMask, value);
    }

    public AssetRef<TextureAsset> OutlineMaskTextureAsset
    {
        get => ReadTextureAsset(StylizedTextureSlot.OutlineMask);
        set => WriteTextureAsset(StylizedTextureSlot.OutlineMask, value);
    }

    public float ShadowStrength
    {
        get => ReadScalar(StylizedScalarSlot.ShadowStrength);
        set => WriteScalar(StylizedScalarSlot.ShadowStrength, value);
    }

    public float ShadowThreshold
    {
        get => ReadScalar(StylizedScalarSlot.ShadowThreshold);
        set => WriteScalar(StylizedScalarSlot.ShadowThreshold, value);
    }

    public float ShadowSoftness
    {
        get => ReadScalar(StylizedScalarSlot.ShadowSoftness);
        set => WriteScalar(StylizedScalarSlot.ShadowSoftness, value);
    }

    public float MatcapStrength
    {
        get => ReadScalar(StylizedScalarSlot.MatcapStrength);
        set => WriteScalar(StylizedScalarSlot.MatcapStrength, value);
    }

    public float RimStrength
    {
        get => ReadScalar(StylizedScalarSlot.RimStrength);
        set => WriteScalar(StylizedScalarSlot.RimStrength, value);
    }

    public float RimWidth
    {
        get => ReadScalar(StylizedScalarSlot.RimWidth);
        set => WriteScalar(StylizedScalarSlot.RimWidth, value);
    }

    public float OutlineWidth
    {
        get => ReadScalar(StylizedScalarSlot.OutlineWidth);
        set => WriteScalar(StylizedScalarSlot.OutlineWidth, value);
    }

    public bool DoubleSided
    {
        get
        {
            unsafe
            {
                byte value;
                ThrowIfFailed(NativeMethods.acacia_material_get_stylized_double_sided(
                    IdLo,
                    IdHi,
                    (nint)(&value)));
                return value != 0;
            }
        }
        set => ThrowIfFailed(NativeMethods.acacia_material_set_stylized_double_sided(
            IdLo,
            IdHi,
            value ? (byte)1 : (byte)0));
    }

    private enum StylizedTextureSlot : byte
    {
        Normal = 0,
        Shade = 1,
        ShadeMask = 2,
        Matcap = 3,
        MatcapMask = 4,
        RimMask = 5,
        OutlineMask = 6,
    }

    private enum StylizedColorSlot : byte
    {
        Shade = 0,
        Rim = 1,
        Outline = 2,
    }

    private enum StylizedScalarSlot : byte
    {
        ShadowStrength = 0,
        ShadowThreshold = 1,
        ShadowSoftness = 2,
        MatcapStrength = 3,
        RimStrength = 4,
        RimWidth = 5,
        OutlineWidth = 6,
    }

    private AssetRef<TextureAsset> ReadTextureAsset(StylizedTextureSlot slot)
    {
        unsafe
        {
            byte* assetId = stackalloc byte[16];
            ThrowIfFailed(NativeMethods.acacia_material_get_stylized_texture(
                IdLo,
                IdHi,
                (byte)slot,
                (nint)assetId));
            return AssetRef<TextureAsset>.From(AssetId.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(assetId, 16))));
        }
    }

    private void WriteTextureAsset(StylizedTextureSlot slot, AssetRef<TextureAsset> texture)
    {
        unsafe
        {
            byte* assetId = stackalloc byte[16];
            UuidConvert.ToBigEndian(texture.Id.Value, new Span<byte>(assetId, 16));
            ThrowIfFailed(NativeMethods.acacia_material_set_stylized_texture(
                IdLo,
                IdHi,
                (byte)slot,
                (nint)assetId));
        }
    }

    private Color ReadColor(StylizedColorSlot slot)
    {
        unsafe
        {
            float r, g, b, a;
            ThrowIfFailed(NativeMethods.acacia_material_get_stylized_color(
                IdLo,
                IdHi,
                (byte)slot,
                (nint)(&r),
                (nint)(&g),
                (nint)(&b),
                (nint)(&a)));
            return new Color(r, g, b, a);
        }
    }

    private void WriteColor(StylizedColorSlot slot, Color color)
    {
        ThrowIfFailed(NativeMethods.acacia_material_set_stylized_color(
            IdLo,
            IdHi,
            (byte)slot,
            color.R,
            color.G,
            color.B,
            color.A));
    }

    private float ReadScalar(StylizedScalarSlot slot)
    {
        unsafe
        {
            float value;
            ThrowIfFailed(NativeMethods.acacia_material_get_stylized_scalar(
                IdLo,
                IdHi,
                (byte)slot,
                (nint)(&value)));
            return value;
        }
    }

    private void WriteScalar(StylizedScalarSlot slot, float value)
    {
        ThrowIfFailed(NativeMethods.acacia_material_set_stylized_scalar(
            IdLo,
            IdHi,
            (byte)slot,
            value));
    }
}
