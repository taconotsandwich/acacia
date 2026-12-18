namespace Acacia.Engine.Audio;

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

    public string Name =>
        AssetServerAssetInterop.ReadUtf8(
            Handle,
            NativeMethods.acacia_audio_snapshot_get_name,
            "Audio snapshot is not loaded."
        );
    public float FadeInSeconds =>
        AssetServerAssetInterop.RequireNonNegative(
            NativeMethods.acacia_audio_snapshot_get_fade_in(Handle),
            "Audio snapshot is not loaded."
        );
    public float FadeOutSeconds =>
        AssetServerAssetInterop.RequireNonNegative(
            NativeMethods.acacia_audio_snapshot_get_fade_out(Handle),
            "Audio snapshot is not loaded."
        );
}
