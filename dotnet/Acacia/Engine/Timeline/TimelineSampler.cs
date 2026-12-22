using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Stateless helpers that turn a <see cref="TimelineTrack"/> and a timeline-relative time
/// into the (active clip, local time, blend weight) tuple a <see cref="TimelineClip"/> binder
/// needs. Sampling is a pure function of the inputs -- no instance state -- so seek, scrub,
/// and network sync produce identical output regardless of playback history.
/// </summary>
/// <remarks>
/// The verifiable properties (linear sampling correctness, seek correctness, blend weight
/// normalization) have direct unit-test coverage alongside this class.
/// </remarks>
internal static class TimelineSampler
{
    /// <summary>
    /// Local time inside <paramref name="clip"/> after applying its speed multiplier:
    /// <c>u = (timelineTime - StartTime) * SpeedMultiplier</c>. Outside the clip's range, the
    /// <see cref="CurveExtrapolation"/> on that side maps <c>u</c> into <c>[0, L]</c>, where
    /// <c>L = Duration * SpeedMultiplier</c>, through the curve wrap function
    /// <c>acacia_curve_wrap_time</c>, as a <see cref="Curve{T}"/> wraps a time into its keyed
    /// range. With no extrapolation on that side, or on a clip that cannot extrapolate, <c>u</c>
    /// is returned unmapped. Returns 0 when the clip duration is zero (instantaneous event clips).
    /// </summary>
    public static float ClipLocalTime(TimelineClip clip, float timelineTime)
    {
        ArgumentNullException.ThrowIfNull(clip);
        if (clip.Duration <= 0f)
            return 0f;

        float local = (timelineTime - clip.StartTime) * clip.SpeedMultiplier;
        return ExtrapolationAt(clip, timelineTime) is { } mode
            ? WrapTime(mode, local, clip.Duration * clip.SpeedMultiplier)
            : local;
    }

    /// <summary>
    /// Normalized time in <c>[0, 1]</c> across <paramref name="clip"/>'s duration. Where the
    /// clip extrapolates, it is the mapped <see cref="ClipLocalTime"/> divided by the local
    /// length <c>Duration * SpeedMultiplier</c>; elsewhere it clamps to the bounds so curve
    /// samplers can use it without further validation. Returns 0 for zero-duration clips.
    /// </summary>
    public static float ClipNormalizedTime(TimelineClip clip, float timelineTime)
    {
        ArgumentNullException.ThrowIfNull(clip);
        if (clip.Duration <= 0f)
            return 0f;
        if (ExtrapolationAt(clip, timelineTime) is not null)
            return ClipLocalTime(clip, timelineTime) / (clip.Duration * clip.SpeedMultiplier);

        float local = (timelineTime - clip.StartTime) / clip.Duration;
        if (local < 0f)
            return 0f;
        if (local > 1f)
            return 1f;
        return local;
    }

    /// <summary>
    /// Blend weight contributed by <paramref name="clip"/> at <paramref name="timelineTime"/>.
    /// Inside the clip with no in/out ramps the weight is 1; in-ramp lifts from 0 to 1 during
    /// the first <see cref="TimelineClip.BlendInDuration"/> seconds; out-ramp falls from 1 to
    /// 0 over the trailing <see cref="TimelineClip.BlendOutDuration"/> seconds. Outside the
    /// clip the weight is 1 on a side the clip extrapolates and 0 otherwise: ramps apply only
    /// inside the clip's range. Which clip fills a gap on a track is decided by
    /// <see cref="FindExtrapolatingClip"/>.
    /// </summary>
    public static float ClipBlendWeight(TimelineClip clip, float timelineTime)
    {
        ArgumentNullException.ThrowIfNull(clip);
        if (clip.Duration <= 0f)
        {
            // Instantaneous events contribute weight 1 exactly at their start time, 0 elsewhere.
            return AcaciaMath.Approximately(timelineTime, clip.StartTime) ? 1f : 0f;
        }

        if (timelineTime < clip.StartTime || timelineTime >= clip.EndTime)
            return ExtrapolationAt(clip, timelineTime) is null ? 0f : 1f;

        float weight = 1f;

        if (clip.BlendInDuration > 0f)
        {
            float intoClip = timelineTime - clip.StartTime;
            if (intoClip < clip.BlendInDuration)
            {
                float ratio = intoClip / clip.BlendInDuration;
                weight = MathF.Min(weight, clip.BlendInCurve.Evaluate(ratio));
            }
        }

        if (clip.BlendOutDuration > 0f)
        {
            float untilEnd = clip.EndTime - timelineTime;
            if (untilEnd < clip.BlendOutDuration)
            {
                float ratio = untilEnd / clip.BlendOutDuration;
                weight = MathF.Min(weight, clip.BlendOutCurve.Evaluate(ratio));
            }
        }

        return weight;
    }

    /// <summary>
    /// Find up to two active clips on a track at <paramref name="timelineTime"/>. Assumes the
    /// track's clips are sorted by <see cref="TimelineClip.StartTime"/> (the invariant the
    /// <see cref="TimelineTrack"/> AddClip helper preserves). If more than two clips are
    /// simultaneously inside the time, the first two encountered are returned; the validator
    /// rejects three-way overlaps at build time so this never happens for shipped data.
    /// </summary>
    public static ActiveClipPair FindActiveClips(TimelineTrack track, float timelineTime)
    {
        ArgumentNullException.ThrowIfNull(track);

        TimelineClip? primary = null;
        TimelineClip? secondary = null;

        foreach (var clip in track.Clips)
        {
            if (clip.Duration <= 0f)
            {
                if (!AcaciaMath.Approximately(timelineTime, clip.StartTime))
                    continue;
            }
            else if (timelineTime < clip.StartTime || timelineTime >= clip.EndTime)
            {
                continue;
            }

            if (primary is null)
            {
                primary = clip;
            }
            else if (secondary is null)
            {
                secondary = clip;
            }
            else
            {
                // Three-way overlap is a build-time error; ignore additional clips at runtime
                // so a misconfigured asset cannot crash playback.
                break;
            }
        }

        return new ActiveClipPair(primary, secondary);
    }

    /// <summary>
    /// Find the clip whose extrapolation fills <paramref name="track"/> at
    /// <paramref name="timelineTime"/>. Returns null when a clip's range contains the time
    /// (<see cref="FindActiveClips"/> resolves it), when the time is before 0, or when no clip
    /// claims the gap around it.
    /// </summary>
    /// <remarks>
    /// The gap after clip A and before the next clip B belongs to A's
    /// <see cref="TimelineClip.PostExtrapolation"/> when A extrapolates there, else to B's
    /// <see cref="TimelineClip.PreExtrapolation"/>. The first clip's pre-extrapolation reaches
    /// back to time 0 and the last clip's post-extrapolation has no end. Zero-duration clips
    /// neither bound nor fill a gap. A gap claimed by two clips is a validation error; here the
    /// first claimant in track order wins, post-extrapolation first.
    /// </remarks>
    public static TimelineClip? FindExtrapolatingClip(TimelineTrack track, float timelineTime)
    {
        ArgumentNullException.ThrowIfNull(track);
        if (float.IsNaN(timelineTime) || timelineTime < 0f)
            return null;

        // The gap runs from the latest clip end at or before the time to the earliest clip
        // start after it.
        float gapStart = float.NegativeInfinity;
        float gapEnd = float.PositiveInfinity;
        foreach (var clip in track.Clips)
        {
            if (clip.Duration <= 0f)
                continue;
            if (timelineTime >= clip.StartTime && timelineTime < clip.EndTime)
                return null;
            if (clip.EndTime <= timelineTime)
                gapStart = MathF.Max(gapStart, clip.EndTime);
            else
                gapEnd = MathF.Min(gapEnd, clip.StartTime);
        }

        TimelineClip? next = null;
        foreach (var clip in track.Clips)
        {
            if (clip.EndTime == gapStart && ExtrapolatesAfter(clip))
                return clip;
            if (next is null && clip.StartTime == gapEnd && ExtrapolatesBefore(clip))
                next = clip;
        }
        return next;
    }

    /// <summary>
    /// True when <paramref name="clip"/> can extrapolate: a curve clip whose local length
    /// <c>Duration * SpeedMultiplier</c> is positive and finite. Extrapolation authored on any
    /// other clip is a validation error and is not sampled.
    /// </summary>
    internal static bool CanExtrapolate(TimelineClip clip)
    {
        float length = clip.Duration * clip.SpeedMultiplier;
        return clip is ITimelineCurveClip && length > 0f && float.IsFinite(length);
    }

    /// <summary>
    /// True for the modes that map a clip's time: <see cref="CurveExtrapolation.Clamp"/>,
    /// <see cref="CurveExtrapolation.Loop"/> and <see cref="CurveExtrapolation.PingPong"/>.
    /// <see cref="CurveExtrapolation.LoopWithOffset"/> and <see cref="CurveExtrapolation.Linear"/>
    /// wrap time as <c>Loop</c> and <c>Clamp</c> do and differ only in the curve values they give,
    /// which a clip's time mapping cannot express.
    /// </summary>
    internal static bool MapsClipTime(CurveExtrapolation mode) =>
        mode is CurveExtrapolation.Clamp or CurveExtrapolation.Loop or CurveExtrapolation.PingPong;

    /// <summary>True when <paramref name="clip"/> fills the gap before its start.</summary>
    internal static bool ExtrapolatesBefore(TimelineClip clip) => Effective(clip, clip.PreExtrapolation) is not null;

    /// <summary>True when <paramref name="clip"/> fills the gap after its end.</summary>
    internal static bool ExtrapolatesAfter(TimelineClip clip) => Effective(clip, clip.PostExtrapolation) is not null;

    /// <summary>
    /// The mode that maps <paramref name="timelineTime"/> for <paramref name="clip"/>: its
    /// pre- or post-extrapolation outside its range, and null inside it or when the clip cannot
    /// extrapolate.
    /// </summary>
    private static CurveExtrapolation? ExtrapolationAt(TimelineClip clip, float timelineTime)
    {
        if (timelineTime < clip.StartTime)
            return Effective(clip, clip.PreExtrapolation);
        if (timelineTime >= clip.EndTime)
            return Effective(clip, clip.PostExtrapolation);
        return null;
    }

    private static CurveExtrapolation? Effective(TimelineClip clip, CurveExtrapolation? mode) =>
        mode is { } set && MapsClipTime(set) && CanExtrapolate(clip) ? set : null;

    /// <summary>
    /// Map <paramref name="local"/> into <c>[0, length]</c> with <paramref name="mode"/> on both
    /// sides, through the curve wrap function every <see cref="Curve{T}"/> wraps its stepped
    /// samples with.
    /// </summary>
    private static unsafe float WrapTime(CurveExtrapolation mode, float local, float length)
    {
        float wrapped = 0f;
        StatusCode status = NativeMethods.acacia_curve_wrap_time(
            0f,
            length,
            (byte)mode,
            (byte)mode,
            local,
            (IntPtr)(&wrapped)
        );
        if (status != StatusCode.Ok)
            throw new ArgumentOutOfRangeException(
                nameof(local),
                local,
                $"Clip local time cannot be wrapped into [0, {length}] with {mode}: {status}."
            );
        return wrapped;
    }

    // ------------------------------------------------------------------
    // Crossfade blends -- weighted-average normalization.
    // ------------------------------------------------------------------

    /// <summary>
    /// Linear weighted blend for scalar tracks. Returns <paramref name="valueA"/> when both
    /// weights are zero (no contribution to apply).
    /// </summary>
    public static float Blend(float valueA, float valueB, float weightA, float weightB)
    {
        float total = weightA + weightB;
        if (total <= 0f)
            return valueA;
        float alpha = weightB / total;
        return valueA + (valueB - valueA) * alpha;
    }

    /// <summary>Linear weighted blend for vector tracks.</summary>
    public static Vector3 Blend(Vector3 valueA, Vector3 valueB, float weightA, float weightB)
    {
        float total = weightA + weightB;
        if (total <= 0f)
            return valueA;
        float alpha = weightB / total;
        return Vector3.Lerp(valueA, valueB, alpha);
    }

    /// <summary>
    /// Spherical weighted blend for rotation tracks. Uses System.Numerics.Quaternion.Slerp,
    /// which already takes the shortest arc when the dot product is negative.
    /// </summary>
    public static Quaternion Blend(Quaternion valueA, Quaternion valueB, float weightA, float weightB)
    {
        float total = weightA + weightB;
        if (total <= 0f)
            return valueA;
        float alpha = weightB / total;
        return Quaternion.Slerp(valueA, valueB, alpha);
    }
}
