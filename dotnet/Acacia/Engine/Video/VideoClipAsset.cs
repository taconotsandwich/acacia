namespace Acacia.Engine.Video;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_VIDEO
/// <summary>Decoded video clip loaded through the AssetServer for UI video playback.</summary>
[AssetCatalogType("acacia.video.videoclip")]
public sealed class VideoClipAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal VideoClipAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
#endif
