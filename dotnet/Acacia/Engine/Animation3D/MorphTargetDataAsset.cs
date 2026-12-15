#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>Morph target data loaded through the AssetServer.</summary>
[AssetCatalogType("acacia.animation3d.morphtargetdata")]
public sealed class MorphTargetDataAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal MorphTargetDataAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
