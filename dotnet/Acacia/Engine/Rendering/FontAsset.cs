namespace Acacia.Engine.Rendering;

/// <summary>A packaged OpenType or TrueType font shared by UI and world text.</summary>
[AssetCatalogType("acacia.text.font")]
public sealed class FontAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal FontAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
