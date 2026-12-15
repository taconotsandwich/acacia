namespace Acacia.Engine.Animation3D;

/// <summary>3D skeletal animation clip metadata loaded through the AssetServer.</summary>
[AssetCatalogType("acacia.animation3d.animationclip3d")]
public sealed class AnimationClipAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal AnimationClipAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Clip duration in seconds.</summary>
    public float Duration =>
        AssetServerAssetInterop.RequireNonNegative(
            NativeMethods.acacia_animation_clip_duration(Handle),
            "AnimationClipAsset is not loaded."
        );

    /// <summary>Animation sample rate in Hz.</summary>
    public float SampleRate =>
        AssetServerAssetInterop.RequirePositive(
            NativeMethods.acacia_animation_clip_sample_rate(Handle),
            "AnimationClipAsset is not loaded."
        );

    /// <summary>Total number of animation tracks.</summary>
    public int TrackCount =>
        AssetServerAssetInterop.RequireNonNegative(
            NativeMethods.acacia_animation_clip_track_count(Handle),
            "AnimationClipAsset is not loaded."
        );
}
