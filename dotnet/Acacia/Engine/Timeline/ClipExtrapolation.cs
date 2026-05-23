namespace Acacia.Engine.Timeline;

/// <summary>
/// How a <see cref="TimelineClip"/> produces a value at times outside its
/// <c>[StartTime, StartTime + Duration)</c> range.
/// </summary>
/// <remarks>
/// Spec: the design notes section 5.1.
/// </remarks>
public enum ClipExtrapolation : byte
{
    /// <summary>No value produced outside the clip's bounds.</summary>
    None = 0,

    /// <summary>Hold the boundary value: the first keyframe before the clip, the last after.</summary>
    Hold = 1,

    /// <summary>Loop the clip's curve indefinitely.</summary>
    Loop = 2,
}
