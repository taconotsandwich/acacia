using Acacia.Engine.Animation;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Clip subtype for the AnimationOverride track. Carries the name of the
/// <c>AnimationGraph</c> float parameter to override and the curve of values the override
/// drives. The pre-override value is runtime state kept by each player's
/// <see cref="AnimationOverrideBinder"/>, not by the shared clip.
/// </summary>
/// <remarks>
/// Spec: the design notes section 4.4. Does not inherit from
/// <see cref="TimelineCurveClip{T}"/> because that type is sealed (and intentionally so --
/// it is the value-track shape and other track types should not extend it transparently).
/// The override clip carries its own curve field.
/// </remarks>
public sealed class TimelineAnimationOverrideClip : TimelineClip
{
    /// <summary>Sampled curve of float values; same role as <see cref="TimelineCurveClip{T}.Curve"/>.</summary>
    public AnimationCurve<float> Curve { get; }

    /// <summary>Name of the <c>AnimationGraph</c> float parameter to override.</summary>
    public string ParameterName { get; }

    /// <summary>Construct an override clip with timing, curve, and the target parameter name.</summary>
    public TimelineAnimationOverrideClip(
        TimelineClipId id,
        float startTime,
        float duration,
        AnimationCurve<float> curve,
        string parameterName)
        : base(id, startTime, duration)
    {
        ArgumentNullException.ThrowIfNull(curve);
        ArgumentException.ThrowIfNullOrEmpty(parameterName);
        Curve = curve;
        ParameterName = parameterName;
    }
}
