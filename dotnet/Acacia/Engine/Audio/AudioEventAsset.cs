namespace Acacia.Engine.Audio;

[AssetCatalogType("acacia.audio.audioevent")]
public sealed class AudioEventAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal AudioEventAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
