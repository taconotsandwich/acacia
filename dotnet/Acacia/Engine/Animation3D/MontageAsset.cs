namespace Acacia.Engine.Animation3D;

/// <summary>Animation montage asset loaded through the AssetServer.</summary>
[AssetCatalogType("acacia.animation3d.montage")]
public sealed class MontageAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal MontageAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
