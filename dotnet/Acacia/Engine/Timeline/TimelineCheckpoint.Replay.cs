namespace Acacia.Engine.Timeline;

/// <summary>How gameplay notifications behave during explicit timeline resimulation.</summary>
public enum TimelineReplayPolicy
{
    /// <summary>Advance event bookkeeping without dispatching markers, zero-duration calls or completion callbacks.</summary>
    SuppressEvents,
    /// <summary>Dispatch again. The caller must restore external gameplay state or make its effects idempotent.</summary>
    DispatchEvents,
}

public sealed partial class TimelineCheckpoint
{
    /// <summary>
    /// Restore and enter a bounded resimulation scope. No gameplay effect is undone.
    /// Audio is stopped and muted while replaying; the next normal playing tick
    /// resynchronizes entered clips at their current local time, not sample-accurately.
    /// Dispose on the script thread between ticks after replaying the desired steps.
    /// </summary>
    public TimelineReplay BeginReplay(TimelineReplayPolicy policy)
    {
        EnumGuards.ThrowIfUndefined(policy, nameof(policy));
        Enter();
        try
        {
            ValidateRestore();
            RestoreState();
            return new TimelineReplay(_players.Select(state => state.Player).ToArray(), policy);
        }
        finally { t_busy = false; }
    }
}

/// <summary>An explicit, non-overlapping timeline resimulation scope. Dispose before normal playback resumes.</summary>
public sealed class TimelineReplay : IDisposable
{
    private TimelinePlayer[]? _players;
    internal TimelineReplayPolicy Policy { get; }

    internal TimelineReplay(TimelinePlayer[] players, TimelineReplayPolicy policy)
    {
        Policy = policy;
        _players = players;
        foreach (var player in players) player.SetReplay(this);
    }

    public void Dispose()
    {
        if (_players is not { } players) return;
        if (!ScriptThread.IsCurrent || players.Any(player => player.IsTicking))
            throw new InvalidOperationException("End timeline replay on the script thread between ticks.");
        foreach (var player in players) player.SetReplay(null);
        _players = null;
    }
}

public partial class TimelinePlayer
{
    private TimelineReplay? _replay;
    /// <summary>True while this player belongs to an explicit checkpoint replay scope.</summary>
    public bool IsReplaying => _replay is not null;
    /// <summary>Custom context binders can use this to suppress their own irreversible notifications.</summary>
    public bool SuppressReplayEvents => _replay?.Policy == TimelineReplayPolicy.SuppressEvents;
    internal bool IsTicking => _ticking;
    internal void SetReplay(TimelineReplay? replay) => _replay = replay;
    internal bool RequiresReplayPolicy => OnFinished is not null || Timeline!.Markers.Count != 0
        || Timeline.Tracks.Any(track => track.Clips.Any(clip => clip.Duration == 0 || clip is TimelineAudioClip));
}
