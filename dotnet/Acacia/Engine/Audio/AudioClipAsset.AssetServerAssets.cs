namespace Acacia.Engine.Audio;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
/// <summary>Audio clip metadata loaded through the AssetServer.</summary>
[AssetCatalogType("acacia.audio.audioclip")]
public sealed partial class AudioClipAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal AudioClipAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    /// <summary>
    /// Native handle for this audio clip asset. The handle is only valid while the
    /// asset is loaded; holding a handle does not keep the asset alive, and a
    /// handle obtained before an unload must not be passed back to the engine.
    /// </summary>
    public ulong Handle => _state.Handle;

    /// <summary>Clip duration in seconds.</summary>
    public double Duration =>
        AssetServerAssetInterop.RequireNonNegative(
            NativeMethods.acacia_audio_clip_duration(Handle),
            "AudioClipAsset is not loaded."
        );

    /// <summary>Number of audio channels.</summary>
    public int Channels =>
        AssetServerAssetInterop.RequirePositive(
            NativeMethods.acacia_audio_clip_channels(Handle),
            "AudioClipAsset is not loaded."
        );

    /// <summary>Sample rate in Hz.</summary>
    public int SampleRate =>
        AssetServerAssetInterop.RequirePositive(
            NativeMethods.acacia_audio_clip_sample_rate(Handle),
            "AudioClipAsset is not loaded."
        );

    /// <summary>Whether the clip is buffered in memory or represented as streaming source metadata.</summary>
    public AudioClipLoadType LoadType =>
        AssetServerAssetInterop.RequireDefined<AudioClipLoadType>(
            AssetServerAssetInterop.RequireNonNegative(
                NativeMethods.acacia_audio_clip_load_type(Handle),
                "AudioClipAsset is not loaded."
            ),
            "AudioClipAsset returned an unknown load type."
        );
}
#endif
