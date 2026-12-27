namespace Acacia.Engine.Animation2D;

/// <summary>An immutable 2D skeletal skin asset mapping slots to attachments.</summary>
[AssetCatalogType("acacia.animation2d.skin2d")]
public sealed class Skin2DAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal Skin2DAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
