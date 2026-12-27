#nullable enable

namespace Acacia.Engine.Animation2D;

/// <summary>2D animation montage asset loaded through the AssetServer.</summary>
[AssetCatalogType("acacia.animation2d.montage")]
public sealed class Montage2DAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal Montage2DAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
