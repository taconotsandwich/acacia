namespace Acacia.Engine.Timeline;

/// <summary>An explicit, non-overlapping timeline resimulation scope. Dispose before normal playback resumes.</summary>
internal sealed class TimelineReplay : IDisposable
{
    private TimelinePlayer[]? _players;
    internal TimelineReplayPolicy Policy { get; }

    internal TimelineReplay(TimelinePlayer[] players, TimelineReplayPolicy policy)
    {
        Policy = policy;
        _players = players;
        foreach (var player in players)
            player.SetReplay(this);
    }

    public void Dispose()
    {
        if (_players is not { } players)
            return;
        if (!ScriptThread.IsCurrent || players.Any(player => player.IsTicking))
            throw new InvalidOperationException("End timeline replay on the script thread between ticks.");
        foreach (var player in players)
            player.SetReplay(null);
        _players = null;
    }
}
