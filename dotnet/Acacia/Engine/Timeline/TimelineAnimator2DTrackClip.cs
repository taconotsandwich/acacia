#nullable enable
using Acacia.Engine.Animation2D;

namespace Acacia.Engine.Timeline;

/// <summary>Clip payload for the <c>Animator2DTrack</c> timeline track.</summary>
internal sealed class TimelineAnimator2DTrackClip : TimelineClip
{
    public AssetRef<AnimationClip2DAsset> Clip { get; }
    public int Track { get; }
    public bool Looped { get; }
    public TrackMixBlend MixBlend { get; }
    public float Speed { get; }
    public float FadeInSeconds { get; }
    public float FadeOutSeconds { get; }

    internal TimelineAnimator2DTrackClip(
        TimelineClipId id,
        float startTime,
        float duration,
        AssetRef<AnimationClip2DAsset> clip,
        int track,
        bool looped,
        TrackMixBlend mixBlend,
        float speed,
        float fadeInSeconds,
        float fadeOutSeconds
    )
        : base(id, startTime, duration)
    {
        Clip = clip;
        Track = track;
        Looped = looped;
        MixBlend = mixBlend;
        Speed = speed;
        FadeInSeconds = fadeInSeconds;
        FadeOutSeconds = fadeOutSeconds;
    }
}
