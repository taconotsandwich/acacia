namespace Acacia.Engine.Timeline;

/// <summary>
/// General control clip. The controlled object is addressed by an explicit binding slot id.
/// </summary>
public sealed class TimelineControlClip : TimelineClip
{
    internal TimelineControlClip(
        TimelineClipId id,
        float startTime,
        float duration,
        TimelineBindingId controlledBindingId,
        TimelineControlMode mode
    )
        : base(id, startTime, duration)
    {
        ControlledBindingId = controlledBindingId;
        Mode = mode;
    }

    /// <summary>Binding slot controlled by this clip.</summary>
    public TimelineBindingId ControlledBindingId { get; }

    /// <summary>Control operation to perform while the clip is active.</summary>
    public TimelineControlMode Mode { get; }
}
