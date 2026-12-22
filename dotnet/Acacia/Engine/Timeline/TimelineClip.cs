using Acacia.Engine.Curves;

namespace Acacia.Engine.Timeline;

/// <summary>
/// A time-bounded segment on a <see cref="TimelineTrack"/>. Carries shared timing and blend
/// metadata; track-specific payload (curves, audio handles, method targets) is attached by the
/// concrete clip subtype introduced when binders land.
/// </summary>
/// <remarks>
/// <para>
/// Reuses <see cref="Ease"/> from <c>Acacia.Engine</c> rather than introducing a parallel
/// <c>EaseKind</c> enum -- the existing easing set covers every curve timelines use and the
/// rest of the engine.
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
    /// Construct a clip with its immutable timing boundaries. Defaults: speed = 1, blends at 0
    /// with linear curves, no extrapolation (null on both sides).
    /// </summary>
    internal TimelineClip(TimelineClipId id, float startTime, float duration)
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
    /// on value tracks a zero-duration clip is a build-time warning.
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

    /// <summary>
    /// How a curve clip fills the time before <see cref="StartTime"/>, or null when it produces
    /// no value there. See <see cref="PostExtrapolation"/> for the modes a clip takes.
    /// </summary>
    public CurveExtrapolation? PreExtrapolation { get; set; }

    /// <summary>
    /// How a curve clip fills the time from <see cref="EndTime"/> on, or null when it produces
    /// no value there.
    /// </summary>
    /// <remarks>
    /// <para>
    /// The clip maps its local time <c>u = (t - StartTime) * SpeedMultiplier</c> into its local
    /// length <c>L = Duration * SpeedMultiplier</c> through the wrap a <see cref="Curve{T}"/>
    /// applies to its own keyed range: <see cref="CurveExtrapolation.Clamp"/> holds 0 before the
    /// clip and <c>L</c> after it, <see cref="CurveExtrapolation.Loop"/> repeats the clip, and
    /// <see cref="CurveExtrapolation.PingPong"/> plays it forward, then backward. A clip maps
    /// time only, so <see cref="CurveExtrapolation.LoopWithOffset"/> and
    /// <see cref="CurveExtrapolation.Linear"/>, which change a curve's values, are validation
    /// errors and are not sampled.
    /// </para>
    /// <para>
    /// Extrapolation fills gaps only: a time inside any clip's range on the track is sampled from
    /// the clips that contain it. The gap after a clip belongs to its post-extrapolation when set,
    /// else to the next clip's pre-extrapolation. The first clip's pre-extrapolation reaches back
    /// to time 0 and the last clip's post-extrapolation has no end. A clip filling a gap
    /// contributes full weight (times the player weight); its blend ramps apply only inside its
    /// range. Only curve clips with a positive local length extrapolate; the validator rejects
    /// extrapolation on any other clip, a gap claimed by two clips, and a clip that fills a gap on
    /// the side where it ramps its weight.
    /// </para>
    /// </remarks>
    public CurveExtrapolation? PostExtrapolation { get; set; }

    /// <summary>End time in seconds: <c>StartTime + Duration</c>.</summary>
    public float EndTime => StartTime + Duration;
}
