namespace Acacia.Engine.Timeline;

public partial class TimelinePlayer
{
    private TimelineReplay? _replay;

    /// <summary>True while this player belongs to an explicit checkpoint replay scope.</summary>
    public bool IsReplaying => _replay is not null;

    /// <summary>Custom context binders can use this to suppress their own irreversible notifications.</summary>
    public bool SuppressReplayEvents => _replay?.Policy == TimelineReplayPolicy.SuppressEvents;
    internal bool IsTicking => _ticking;

    internal void SetReplay(TimelineReplay? replay) => _replay = replay;

    internal bool RequiresReplayPolicy =>
        OnFinished is not null
        || Timeline!.Markers.Count != 0
        || Timeline.Tracks.Any(track => track.Clips.Any(clip => clip.Duration == 0 || clip is TimelineAudioClip));
}
