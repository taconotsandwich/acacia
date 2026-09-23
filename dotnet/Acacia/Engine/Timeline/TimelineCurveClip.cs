using Acacia.Engine.Animation;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Value-track clip carrying an <see cref="AnimationCurve{T}"/>. Used by Transform Position /
/// Rotation / Scale, Animation Override, and any user-defined value track.
/// </summary>
/// <remarks>
/// Spec: the design notes sections 4.1 and 5. The base <see cref="TimelineClip"/> owns
/// timing and blend metadata; this subclass attaches the typed payload.
/// </remarks>
public sealed class TimelineCurveClip<T> : TimelineClip, ITimelineCurveClip
{
    /// <summary>The sampled curve. Time domain is local to the clip (0..Duration).</summary>
    public AnimationCurve<T> Curve { get; }

    /// <summary>Construct a curve clip with timing and the sampled curve payload.</summary>
    public TimelineCurveClip(TimelineClipId id, float startTime, float duration, AnimationCurve<T> curve)
        : base(id, startTime, duration)
    {
        ArgumentNullException.ThrowIfNull(curve);
        Curve = curve;
    }
}

/// <summary>
/// Non-generic view of <see cref="TimelineCurveClip{T}"/>: validation recognizes a value clip of
/// any curve type with one type test instead of a list of closed generic types.
/// </summary>
internal interface ITimelineCurveClip;
