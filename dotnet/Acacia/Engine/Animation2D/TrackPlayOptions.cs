#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Options for playing or chaining an <see cref="AnimationClip2DAsset"/> on a
/// track of an <see cref="Animator2D"/>.
/// </summary>
public struct TrackPlayOptions
{
    /// <summary>Whether the clip loops continuously.</summary>
    public bool Looped { get; set; }

    /// <summary>Crossfade duration and easing curve from the previous entry.</summary>
    public AnimationFade Fade { get; set; }

    /// <summary>How this track entry combines with lower tracks.</summary>
    public TrackMixBlend MixBlend { get; set; }

    /// <summary>Track weight multiplier in [0, 1].</summary>
    public float Alpha { get; set; }

    /// <summary>Playback speed multiplier.</summary>
    public float Speed { get; set; }

    /// <summary>Hold the outgoing pose during crossfade instead of resetting to setup.</summary>
    public bool HoldPrevious { get; set; }

    /// <summary>Interpolate rotations along the shortest angular arc.</summary>
    public bool ShortestRotation { get; set; }

    /// <summary>Minimum mix weight required for animation tag events to fire.</summary>
    public float EventThreshold { get; set; }

    /// <summary>Minimum mix weight required for slot attachment keys to apply.</summary>
    public float AttachmentThreshold { get; set; }

    /// <summary>Minimum mix weight required for draw-order keys to apply.</summary>
    public float DrawOrderThreshold { get; set; }

    /// <summary>Optional owner that tracks and cancels this playback on exit.</summary>
    public PlaybackOwner Owner { get; set; }

    public TrackPlayOptions()
    {
        Looped = false;
        Fade = default;
        MixBlend = TrackMixBlend.Replace;
        Alpha = 1f;
        Speed = 1f;
        HoldPrevious = false;
        ShortestRotation = true;
        EventThreshold = 0f;
        AttachmentThreshold = 0f;
        DrawOrderThreshold = 0f;
        Owner = default;
    }

    public TrackPlayOptions(
        bool looped,
        AnimationFade fade = default,
        TrackMixBlend mixBlend = TrackMixBlend.Replace,
        float alpha = 1f,
        float speed = 1f,
        bool holdPrevious = false,
        bool shortestRotation = true,
        float eventThreshold = 0f,
        float attachmentThreshold = 0f,
        float drawOrderThreshold = 0f,
        PlaybackOwner owner = default
    )
    {
        Looped = looped;
        Fade = fade;
        MixBlend = mixBlend;
        Alpha = alpha;
        Speed = speed;
        HoldPrevious = holdPrevious;
        ShortestRotation = shortestRotation;
        EventThreshold = eventThreshold;
        AttachmentThreshold = attachmentThreshold;
        DrawOrderThreshold = drawOrderThreshold;
        Owner = owner;
    }
}
