using Acacia.Engine.Tweening;

namespace Acacia.Engine.Timeline;

/// <summary>
/// A time-bounded segment on a <see cref="TimelineTrack"/>. Carries shared timing and blend
/// metadata; track-specific payload (curves, audio handles, method targets) is attached by the
/// concrete clip subtype introduced when binders land (see the design notes section 6 codegen).
/// </summary>
/// <remarks>
/// <para>
/// Spec: the design notes section 5.1. Reuses <see cref="Ease"/> from
/// <c>Acacia.Engine.Tweening</c> rather than introducing a parallel <c>EaseKind</c> enum --
/// the existing easing set covers every curve the spec mentions and the rest of the engine.
/// </para>
/// <para>
/// <see cref="StartTime"/> and <see cref="Duration"/> are construction-time invariants; the
/// rest are post-construction tunables so the editor can drag, resize, and re-blend without
/// rebuilding the clip object.
/// </para>
/// </remarks>
public class TimelineClip
{
    /// <summary>
    /// Construct a clip with its immutable timing boundaries. Defaults match the spec
    /// (speed = 1, blends at 0 with linear curves, no extrapolation).
    /// </summary>
    public TimelineClip(TimelineClipId id, float startTime, float duration)
    {
        if (float.IsNaN(startTime) || float.IsInfinity(startTime))
            throw new ArgumentException("StartTime must be finite.", nameof(startTime));
        if (float.IsNaN(duration) || float.IsInfinity(duration) || duration < 0f)
            throw new ArgumentException("Duration must be finite and non-negative.", nameof(duration));

        Id = id;
        StartTime = startTime;
        Duration = duration;
    }

    /// <summary>Stable authored id for diagnostics, grouping, and editor selection.</summary>
    public TimelineClipId Id { get; }

    /// <summary>Start time in seconds relative to the owning timeline's zero.</summary>
    public float StartTime { get; }

    /// <summary>
    /// Duration in seconds. Zero is permitted for instantaneous events (method-call tracks);
    /// on value tracks a zero-duration clip is a build-time warning (see spec section 5.4).
    /// </summary>
    public float Duration { get; }

    /// <summary>
    /// Playback speed multiplier inside the clip. Default 1. Values &lt; 1 slow down, &gt; 1
    /// speed up. Negative values are not supported; use timeline-level reverse instead.
    /// </summary>
    public float SpeedMultiplier { get; set; } = 1f;

    /// <summary>
    /// Blend-in curve evaluated over <see cref="BlendInDuration"/> seconds from clip start;
    /// weight ramps 0 -&gt; 1.
    /// </summary>
    public Ease BlendInCurve { get; set; } = Ease.Linear;

    /// <summary>Length of the blend-in ramp in seconds. Zero disables the ramp.</summary>
    public float BlendInDuration { get; set; }

    /// <summary>
    /// Blend-out curve evaluated over <see cref="BlendOutDuration"/> seconds before clip end;
    /// weight ramps 1 -&gt; 0.
    /// </summary>
    public Ease BlendOutCurve { get; set; } = Ease.Linear;

    /// <summary>Length of the blend-out ramp in seconds. Zero disables the ramp.</summary>
    public float BlendOutDuration { get; set; }

    /// <summary>How the clip is extrapolated before <see cref="StartTime"/>.</summary>
    public ClipExtrapolation PreExtrapolation { get; set; } = ClipExtrapolation.None;

    /// <summary>How the clip is extrapolated after <c>StartTime + Duration</c>.</summary>
    public ClipExtrapolation PostExtrapolation { get; set; } = ClipExtrapolation.None;

    /// <summary>End time in seconds: <c>StartTime + Duration</c>.</summary>
    public float EndTime => StartTime + Duration;
}
