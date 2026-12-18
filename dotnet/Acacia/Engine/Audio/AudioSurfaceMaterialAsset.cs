namespace Acacia.Engine.Audio;

/// <summary>How a surface treats sound passing through it and reflecting off it.
/// Insert it into a bank to keep it resident for the rooms and rays that name it.</summary>
[AssetCatalogType("acacia.audio.audiosurfacematerial")]
public sealed class AudioSurfaceMaterialAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal AudioSurfaceMaterialAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
