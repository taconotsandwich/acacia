namespace Acacia.Engine.Timeline;

/// <summary>Clip that drives a nested timeline through a time-control binding.</summary>
public sealed class TimelineNestedTimelineClip : TimelineClip
{
    internal TimelineNestedTimelineClip(
        TimelineClipId id,
        float startTime,
        float duration,
        TimelineBindingId timelineBindingId
    )
        : base(id, startTime, duration)
    {
        TimelineBindingId = timelineBindingId;
    }

    /// <summary>Binding slot containing the nested timeline controller.</summary>
    public TimelineBindingId TimelineBindingId { get; }
}
