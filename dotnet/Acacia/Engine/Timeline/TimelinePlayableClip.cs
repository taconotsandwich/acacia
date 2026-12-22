namespace Acacia.Engine.Timeline;

/// <summary>General playable clip. The playable object is resolved by binding id.</summary>
public sealed class TimelinePlayableClip : TimelineClip
{
    internal TimelinePlayableClip(
        TimelineClipId id,
        float startTime,
        float duration,
        TimelineBindingId playableBindingId
    )
        : base(id, startTime, duration)
    {
        PlayableBindingId = playableBindingId;
    }

    /// <summary>Binding slot containing the playable target.</summary>
    public TimelineBindingId PlayableBindingId { get; }
}
