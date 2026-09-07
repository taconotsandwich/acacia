namespace Acacia.Engine;

[AssetCatalogType("acacia.audio.audiosnapshot")]
public sealed class AudioSnapshotAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal AudioSnapshotAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
