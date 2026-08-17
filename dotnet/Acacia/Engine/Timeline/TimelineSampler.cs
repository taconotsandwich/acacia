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
    /// Local time inside <paramref name="clip"/> after applying its speed multiplier.
    /// Returns 0 when the clip duration is zero (instantaneous event clips).
    /// </summary>
    public static float ClipLocalTime(TimelineClip clip, float timelineTime)
    {
        ArgumentNullException.ThrowIfNull(clip);
        if (clip.Duration <= 0f) return 0f;
        return (timelineTime - clip.StartTime) * clip.SpeedMultiplier;
    }

    /// <summary>
    /// Normalized time in <c>[0, 1]</c> across <paramref name="clip"/>'s duration. Clamps to
    /// the bounds so curve samplers can use it without further validation. Returns 0 for
    /// zero-duration clips.
    /// </summary>
    public static float ClipNormalizedTime(TimelineClip clip, float timelineTime)
    {
        ArgumentNullException.ThrowIfNull(clip);
        if (clip.Duration <= 0f) return 0f;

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
    /// clip the weight is 0 regardless of extrapolation mode -- extrapolation governs the
    /// sampled value, not the weight.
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
            return 0f;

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
