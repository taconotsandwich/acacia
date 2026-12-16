using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Value-track clip carrying an <see cref="Curve{T}"/>. Used by Transform Position /
/// Rotation / Scale, Animation Override, and any user-defined value track.
/// </summary>
/// <remarks>
/// The base <see cref="TimelineClip"/> owns timing and blend metadata; this subclass attaches
/// the typed payload.
/// </remarks>
public sealed class TimelineCurveClip<T> : TimelineClip, ITimelineCurveClip
{
    /// <summary>
    /// Whether <typeparamref name="T"/> is a discrete value type: <c>bool</c>, <c>int</c>, an enum
    /// or an <see cref="AssetRef{T}"/>. Its keys step, and writers of one property select a value
    /// instead of blending.
    /// </summary>
    internal static readonly bool IsDiscreteValue =
        typeof(T) == typeof(bool)
        || typeof(T) == typeof(int)
        || typeof(T).IsEnum
        || typeof(T).IsAssignableTo(typeof(IAssetRef));

    /// <summary>The sampled curve. Time domain is local to the clip (0..Duration).</summary>
    public Curve<T> Curve { get; }

    /// <summary>Construct a curve clip with timing and the sampled curve payload.</summary>
    public TimelineCurveClip(TimelineClipId id, float startTime, float duration, Curve<T> curve)
        : base(id, startTime, duration)
    {
        ArgumentNullException.ThrowIfNull(curve);
        Curve = curve;
    }

    bool ITimelineCurveClip.IsDiscrete => IsDiscreteValue;

    bool ITimelineCurveClip.IsEmpty => Curve.Keys.Count == 0;

    CurveInterpolation ITimelineCurveClip.Interpolation => Curve.Interpolation;

    bool ITimelineCurveClip.TryPostDiscrete(
        TimelinePlayer owner,
        EntityRef entity,
        ITrackBinder binder,
        float localTime,
        float weight
    )
    {
        if (!IsDiscreteValue || binder is not ITrackBinder<T> typed)
            return false;
        if (owner.ClaimProperty(entity, typed, weight))
            TimelineBlendCoordinator.PostDiscrete(
                entity,
                typed.PropertyPath,
                Curve.SampleStep(localTime)!,
                weight,
                typed
            );
        return true;
    }
}
