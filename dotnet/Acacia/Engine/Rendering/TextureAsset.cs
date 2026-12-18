namespace Acacia.Engine.Rendering;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
/// <summary>Texture image data loaded through the AssetServer.</summary>
[AssetCatalogType("acacia.image.texture")]
public sealed class TextureAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal TextureAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Texture width in pixels.</summary>
    public int Width =>
        AssetServerAssetInterop.RequirePositive(
            NativeMethods.acacia_texture_asset_width(Handle),
            "TextureAsset is not loaded."
        );

    /// <summary>Texture height in pixels.</summary>
    public int Height =>
        AssetServerAssetInterop.RequirePositive(
            NativeMethods.acacia_texture_asset_height(Handle),
            "TextureAsset is not loaded."
        );

    /// <summary>Texture pixel format.</summary>
    internal Rendering.GraphicsTextureFormat Format
    {
        get
        {
            int value = AssetServerAssetInterop.RequireNonNegative(
                NativeMethods.acacia_texture_asset_format(Handle),
                "TextureAsset is not loaded."
            );
            return AssetServerAssetInterop.RequireDefined<Rendering.GraphicsTextureFormat>(
                value,
                "TextureAsset returned an unknown texture format."
            );
        }
    }

    /// <summary>Number of mip levels stored by this texture asset.</summary>
    public int MipLevelCount =>
        AssetServerAssetInterop.RequirePositive(
            NativeMethods.acacia_texture_asset_mip_count(Handle),
            "TextureAsset is not loaded."
        );
}
#endif
