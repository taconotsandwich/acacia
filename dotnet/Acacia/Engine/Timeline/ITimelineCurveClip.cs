using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Physics2D;

namespace Acacia.Engine.Timeline;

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
    CurveInterpolation Interpolation { get; }

    /// <summary>
    /// Claim the property for <paramref name="owner"/> and post the stepped value at
    /// <paramref name="localTime"/> to <see cref="TimelineBlendCoordinator"/> when the clip keys a
    /// discrete value and <paramref name="binder"/> writes its type. Returns false, posting nothing,
    /// otherwise.
    /// </summary>
    bool TryPostDiscrete(TimelinePlayer owner, EntityRef entity, ITrackBinder binder, float localTime, float weight);
}
