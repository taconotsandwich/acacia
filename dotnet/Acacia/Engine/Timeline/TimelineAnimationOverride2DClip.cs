#nullable enable
using Acacia.Engine.Curves;

namespace Acacia.Engine.Timeline;

/// <summary>Clip payload for the <c>AnimationOverride2D</c> timeline track.</summary>
internal sealed class TimelineAnimationOverride2DClip : TimelineClip
{
    public Curve<float> Curve { get; }
    public string ParameterName { get; }

    internal TimelineAnimationOverride2DClip(
        TimelineClipId id,
        float startTime,
        float duration,
        Curve<float> curve,
        string parameterName
    )
        : base(id, startTime, duration)
    {
        ArgumentNullException.ThrowIfNull(curve);
        ArgumentException.ThrowIfNullOrEmpty(parameterName);
        Curve = curve;
        ParameterName = parameterName;
    }
}
