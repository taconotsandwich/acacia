using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering2D;

/// <summary>A single sprite frame inside a <see cref="TextureAtlasAsset"/>.</summary>
/// <remarks>
/// Backed by the runtime <c>acacia_render2d::sprite_asset::Sprite</c> asset.
/// Only the parent atlas id and the importer-baked pixels-per-unit are
/// exposed today -- the underlying rect/pivot live on the atlas and are
/// resolved by the renderer at draw time.
/// </remarks>
[AssetCatalogType("acacia.render2d.sprite")]
public sealed class SpriteAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal SpriteAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>The parent <see cref="TextureAtlasAsset"/> this sprite frames.</summary>
    public unsafe AssetRef<TextureAtlasAsset> Atlas
    {
        get
        {
            byte* idBytes = stackalloc byte[16];
            StatusCode status = NativeMethods.acacia_sprite_atlas_id(Handle, (IntPtr)idBytes);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Sprite is not loaded", status));
            return AssetRef<TextureAtlasAsset>.From(
                AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)))
            );
        }
    }

    /// <summary>Importer-baked pixels-per-unit scaling factor.</summary>
    public float PixelsPerUnit
    {
        get
        {
            float value = NativeMethods.acacia_sprite_pixels_per_unit(Handle);
            if (!float.IsFinite(value) || value <= 0f)
                throw new InvalidOperationException("Sprite is not loaded.");
            return value;
        }
    }
}
