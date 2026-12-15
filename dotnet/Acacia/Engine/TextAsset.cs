namespace Acacia.Engine;

/// <summary>UTF-8 text loaded through the AssetServer.</summary>
[AssetCatalogType("acacia.loader.text")]
public sealed class TextAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal TextAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>The decoded UTF-8 text.</summary>
    public string Text => AssetServerAssetInterop.ReadUtf8(
        Handle,
        NativeMethods.acacia_text_asset_text,
        "TextAsset is not loaded.");
}
