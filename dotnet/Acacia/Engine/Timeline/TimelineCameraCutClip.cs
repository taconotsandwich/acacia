namespace Acacia.Engine.Timeline;

/// <summary>Instant or ranged camera cut clip.</summary>
public sealed class TimelineCameraCutClip : TimelineClip
{
    internal TimelineCameraCutClip(
        TimelineClipId id,
        float startTime,
        float duration,
        TimelineBindingId cameraBindingId
    )
        : base(id, startTime, duration)
    {
        CameraBindingId = cameraBindingId;
    }

    /// <summary>Camera rig binding selected by this clip.</summary>
    public TimelineBindingId CameraBindingId { get; }
}
