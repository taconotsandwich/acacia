using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tweening;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Stateless helpers that turn a <see cref="TimelineTrack"/> and a timeline-relative time
/// into the (active clip, local time, blend weight) tuple a <see cref="TimelineClip"/> binder
/// needs. Sampling is a pure function of the inputs -- no instance state -- so seek, scrub,
/// and network sync produce identical output regardless of playback history.
/// </summary>
/// <remarks>
/// Spec: the design notes sections 5.2, 5.3, 8.2. The verifiable properties enumerated
/// in section 14 (linear sampling correctness, seek correctness, blend weight normalization)
/// have direct unit-test coverage alongside this class.
/// </remarks>
public static class TimelineSampler
{
    /// <summary>
    /// Resolved set of clips active on a track at a given timeline time, ordered earliest
    /// first. The spec caps overlap at two clips; <see cref="Secondary"/> is null when only
    /// one clip is active.
    /// </summary>
    public readonly record struct ActiveClipPair(
        TimelineClip? Primary,
        TimelineClip? Secondary);

    /// <summary>
    /// Local time inside <paramref name="clip"/> after applying its speed multiplier:
    /// <c>u = (timelineTime - StartTime) * SpeedMultiplier</c>. Outside the clip's range, the
    /// <see cref="ClipExtrapolation"/> mode on that side maps <c>u</c> into the local length
    /// <c>L = Duration * SpeedMultiplier</c>: <see cref="ClipExtrapolation.Hold"/> clamps to 0
    /// before the clip and to <c>L</c> after it, <see cref="ClipExtrapolation.Loop"/> wraps into
    /// <c>[0, L)</c>, and <see cref="ClipExtrapolation.PingPong"/> reflects between 0 and
    /// <c>L</c>. With <see cref="ClipExtrapolation.None"/>, or on a clip that cannot
    /// extrapolate, <c>u</c> is returned unmapped. Returns 0 when the clip duration is zero
    /// (instantaneous event clips).
    /// </summary>
    public static float ClipLocalTime(TimelineClip clip, float timelineTime)
    {
        ArgumentNullException.ThrowIfNull(clip);
        if (clip.Duration <= 0f) return 0f;

        float local = (timelineTime - clip.StartTime) * clip.SpeedMultiplier;
        float length = clip.Duration * clip.SpeedMultiplier;
        return ExtrapolationAt(clip, timelineTime) switch
        {
            ClipExtrapolation.Hold => timelineTime < clip.StartTime ? 0f : length,
            ClipExtrapolation.Loop => Repeat(local, length),
            ClipExtrapolation.PingPong => PingPong(local, length),
            _ => local,
        };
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
        if (clip.Duration <= 0f) return 0f;
        if (ExtrapolationAt(clip, timelineTime) != ClipExtrapolation.None)
            return ClipLocalTime(clip, timelineTime) / (clip.Duration * clip.SpeedMultiplier);

        float local = (timelineTime - clip.StartTime) / clip.Duration;
        if (local < 0f) return 0f;
        if (local > 1f) return 1f;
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
            return ExtrapolationAt(clip, timelineTime) == ClipExtrapolation.None ? 0f : 1f;

        float weight = 1f;

        if (clip.BlendInDuration > 0f)
        {
            float intoClip = timelineTime - clip.StartTime;
            if (intoClip < clip.BlendInDuration)
            {
                float ratio = intoClip / clip.BlendInDuration;
                weight = MathF.Min(weight, EaseEvaluator.Evaluate(clip.BlendInCurve, ratio));
            }
        }

        if (clip.BlendOutDuration > 0f)
        {
            float untilEnd = clip.EndTime - timelineTime;
            if (untilEnd < clip.BlendOutDuration)
            {
                float ratio = untilEnd / clip.BlendOutDuration;
                weight = MathF.Min(weight, EaseEvaluator.Evaluate(clip.BlendOutCurve, ratio));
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
        if (float.IsNaN(timelineTime) || timelineTime < 0f) return null;

        // The gap runs from the latest clip end at or before the time to the earliest clip
        // start after it.
        float gapStart = float.NegativeInfinity;
        float gapEnd = float.PositiveInfinity;
        foreach (var clip in track.Clips)
        {
            if (clip.Duration <= 0f) continue;
            if (timelineTime >= clip.StartTime && timelineTime < clip.EndTime) return null;
            if (clip.EndTime <= timelineTime) gapStart = MathF.Max(gapStart, clip.EndTime);
            else gapEnd = MathF.Min(gapEnd, clip.StartTime);
        }

        TimelineClip? next = null;
        foreach (var clip in track.Clips)
        {
            if (clip.EndTime == gapStart && ExtrapolatesAfter(clip)) return clip;
            if (next is null && clip.StartTime == gapEnd && ExtrapolatesBefore(clip)) next = clip;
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

    /// <summary>True when <paramref name="clip"/> fills the gap before its start.</summary>
    internal static bool ExtrapolatesBefore(TimelineClip clip) =>
        Effective(clip, clip.PreExtrapolation) != ClipExtrapolation.None;

    /// <summary>True when <paramref name="clip"/> fills the gap after its end.</summary>
    internal static bool ExtrapolatesAfter(TimelineClip clip) =>
        Effective(clip, clip.PostExtrapolation) != ClipExtrapolation.None;

    /// <summary>
    /// The mode that maps <paramref name="timelineTime"/> for <paramref name="clip"/>: its
    /// pre- or post-extrapolation outside its range, and <see cref="ClipExtrapolation.None"/>
    /// inside it or when the clip cannot extrapolate.
    /// </summary>
    private static ClipExtrapolation ExtrapolationAt(TimelineClip clip, float timelineTime)
    {
        if (timelineTime < clip.StartTime) return Effective(clip, clip.PreExtrapolation);
        if (timelineTime >= clip.EndTime) return Effective(clip, clip.PostExtrapolation);
        return ClipExtrapolation.None;
    }

    private static ClipExtrapolation Effective(TimelineClip clip, ClipExtrapolation mode) =>
        mode is ClipExtrapolation.Hold or ClipExtrapolation.Loop or ClipExtrapolation.PingPong
        && CanExtrapolate(clip)
            ? mode
            : ClipExtrapolation.None;

    /// <summary>Wrap <paramref name="value"/> into <c>[0, length)</c>, negative values included.</summary>
    private static float Repeat(float value, float length)
    {
        float wrapped = value % length;
        if (wrapped < 0f) wrapped += length;
        return wrapped < length ? wrapped : 0f;
    }

    /// <summary>Reflect <paramref name="value"/> between 0 and <paramref name="length"/>.</summary>
    private static float PingPong(float value, float length)
    {
        float phase = Repeat(value, 2f * length);
        return phase <= length ? phase : 2f * length - phase;
    }

    // ------------------------------------------------------------------
    // Crossfade blends -- weighted-average normalization per spec 5.2.
    // ------------------------------------------------------------------

    /// <summary>
    /// Linear weighted blend for scalar tracks. Returns <paramref name="valueA"/> when both
    /// weights are zero (no contribution to apply).
    /// </summary>
    public static float Blend(float valueA, float valueB, float weightA, float weightB)
    {
        float total = weightA + weightB;
        if (total <= 0f) return valueA;
        float alpha = weightB / total;
        return valueA + (valueB - valueA) * alpha;
    }

    /// <summary>Linear weighted blend for vector tracks.</summary>
    public static Vector3 Blend(Vector3 valueA, Vector3 valueB, float weightA, float weightB)
    {
        float total = weightA + weightB;
        if (total <= 0f) return valueA;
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
        if (total <= 0f) return valueA;
        float alpha = weightB / total;
        return Quaternion.Slerp(valueA, valueB, alpha);
    }
}
