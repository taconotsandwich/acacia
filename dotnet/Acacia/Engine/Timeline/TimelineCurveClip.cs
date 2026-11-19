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
    /// <summary>
    /// Whether <typeparamref name="T"/> is a discrete value type: <c>bool</c>, <c>int</c>, an enum
    /// or an <see cref="AssetRef{T}"/>. Its keys step, and writers of one property select a value
    /// instead of blending.
    /// </summary>
    internal static readonly bool IsDiscreteValue = typeof(T) == typeof(bool) || typeof(T) == typeof(int)
        || typeof(T).IsEnum || typeof(T).IsAssignableTo(typeof(IAssetRef));

    /// <summary>The sampled curve. Time domain is local to the clip (0..Duration).</summary>
    public AnimationCurve<T> Curve { get; }

    /// <summary>Construct a curve clip with timing and the sampled curve payload.</summary>
    public TimelineCurveClip(TimelineClipId id, float startTime, float duration, AnimationCurve<T> curve)
        : base(id, startTime, duration)
    {
        ArgumentNullException.ThrowIfNull(curve);
        Curve = curve;
    }

    bool ITimelineCurveClip.IsDiscrete => IsDiscreteValue;

    bool ITimelineCurveClip.IsEmpty => Curve.Keyframes.Count == 0;

    InterpolationMode ITimelineCurveClip.Interpolation => Curve.Interpolation;

    bool ITimelineCurveClip.TryPostDiscrete(
        TimelinePlayer owner, EntityRef entity, ITrackBinder binder, float localTime, float weight)
    {
        if (!IsDiscreteValue || binder is not ITrackBinder<T> typed) return false;
        if (owner.ClaimProperty(entity, typed, weight))
            TimelineBlendCoordinator.PostDiscrete(entity, typed.PropertyPath, Curve.SampleStep(localTime)!, weight, typed);
        return true;
    }
}

/// <summary>
/// Non-generic view of <see cref="TimelineCurveClip{T}"/>: validation and playback handle a value
/// clip of any curve type with one type test instead of a list of closed generic types.
/// </summary>
internal interface ITimelineCurveClip
{
    /// <summary>Whether the curve keys a discrete value, which steps and is never blended.</summary>
    bool IsDiscrete { get; }

    /// <summary>
    /// Whether the curve has no keys yet. It has no value to write, so the clip drives nothing
    /// instead of writing the type's default over the property.
    /// </summary>
    bool IsEmpty { get; }

    /// <summary>Interpolation mode of the clip's curve.</summary>
    InterpolationMode Interpolation { get; }

    /// <summary>
    /// Claim the property for <paramref name="owner"/> and post the stepped value at
    /// <paramref name="localTime"/> to <see cref="TimelineBlendCoordinator"/> when the clip keys a
    /// discrete value and <paramref name="binder"/> writes its type. Returns false, posting nothing,
    /// otherwise.
    /// </summary>
    bool TryPostDiscrete(TimelinePlayer owner, EntityRef entity, ITrackBinder binder, float localTime, float weight);
}
