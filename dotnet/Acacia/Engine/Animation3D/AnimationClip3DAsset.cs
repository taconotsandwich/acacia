namespace Acacia.Engine.Animation3D;

/// <summary>3D skeletal animation clip metadata loaded through the AssetServer.</summary>
[AssetCatalogType("acacia.animation3d.animationclip3d")]
public sealed class AnimationClip3DAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal AnimationClip3DAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Clip duration in seconds.</summary>
    public float Duration =>
        AssetServerAssetInterop.RequireNonNegative(
            NativeMethods.acacia_animation_clip3d_duration(Handle),
            "AnimationClip3DAsset is not loaded."
        );

    /// <summary>Animation sample rate in Hz.</summary>
    public float SampleRate =>
        AssetServerAssetInterop.RequirePositive(
            NativeMethods.acacia_animation_clip3d_sample_rate(Handle),
            "AnimationClip3DAsset is not loaded."
        );

    /// <summary>Total number of animation tracks.</summary>
    public int TrackCount =>
        AssetServerAssetInterop.RequireNonNegative(
            NativeMethods.acacia_animation_clip3d_track_count(Handle),
            "AnimationClip3DAsset is not loaded."
        );
}
