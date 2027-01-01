#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Options for playing or chaining an <see cref="AnimationClip2DAsset"/> on a
/// track of an <see cref="Animator2D"/>. Options left unset play the clip once at its own speed and
/// full weight.
/// </summary>
public struct TrackPlayOptions
{
    private float? _alpha;
    private float? _speed;
    private bool? _shortestRotation;

    /// <summary>Whether the clip loops continuously.</summary>
    public bool Looped { get; set; }

    /// <summary>
    /// The crossfade from the clip the track shows, or null for the one <see cref="Animator2D.SetMix"/>
    /// holds for the two clips. A fade of 0 seconds cuts.
    /// </summary>
    public AnimationFade? Fade { get; set; }

    /// <summary>How this track entry combines with lower tracks.</summary>
    public TrackMixBlend MixBlend { get; set; }

    /// <summary>Track weight multiplier in [0, 1], 1 unless set.</summary>
    public float Alpha
    {
        get => _alpha ?? 1f;
        set => _alpha = value;
    }

    /// <summary>Playback speed multiplier, 1 unless set.</summary>
    public float Speed
    {
        get => _speed ?? 1f;
        set => _speed = value;
    }

    /// <summary>Hold the outgoing pose during crossfade instead of resetting to setup.</summary>
    public bool HoldPrevious { get; set; }

    /// <summary>Interpolate rotations along the shortest angular arc, as they do unless set.</summary>
    public bool ShortestRotation
    {
        get => _shortestRotation ?? true;
        set => _shortestRotation = value;
    }

    /// <summary>Minimum mix weight required for animation tag events to fire.</summary>
    public float EventThreshold { get; set; }

    /// <summary>Minimum mix weight required for slot attachment keys to apply.</summary>
    public float AttachmentThreshold { get; set; }

    /// <summary>Minimum mix weight required for draw-order keys to apply.</summary>
    public float DrawOrderThreshold { get; set; }

    /// <summary>Optional owner that tracks and cancels this playback on exit.</summary>
    public PlaybackOwner Owner { get; set; }

    public TrackPlayOptions(
        bool looped,
        AnimationFade? fade = null,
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
