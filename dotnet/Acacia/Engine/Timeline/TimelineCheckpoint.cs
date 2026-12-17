namespace Acacia.Engine.Timeline;

/// <summary>
/// An in-process checkpoint of a group of timeline players, including their nested
/// players. Capture after all timeline posts have been flushed; restore between
/// ticks on the script thread. Not a serialized save or a whole-game rollback.
/// </summary>
internal sealed partial class TimelineCheckpoint
{
    private readonly TimelinePlayer.CheckpointState[] _players;
    private readonly TimelineBlendCoordinator.CheckpointOwnership _properties;

    [ThreadStatic]
    private static bool _busy;

    private TimelineCheckpoint(
        TimelinePlayer.CheckpointState[] players,
        TimelineBlendCoordinator.CheckpointOwnership properties
    )
    {
        _players = players;
        _properties = properties;
    }

    /// <summary>Include every player sharing property ownership. Nested players are included automatically.</summary>
    public static TimelineCheckpoint Capture(params TimelinePlayer[] players)
    {
        ArgumentNullException.ThrowIfNull(players);
        Enter();
        try
        {
            if (players.Length == 0)
                throw new ArgumentException("At least one player is required.", nameof(players));
            var group = new List<TimelinePlayer>();
            var visiting = new HashSet<TimelinePlayer>(ReferenceEqualityComparer.Instance);
            var visited = new HashSet<TimelinePlayer>(ReferenceEqualityComparer.Instance);
            foreach (var player in players)
                Visit(player, group, visiting, visited);
            var states = group.Select(player => player.CaptureTimelineState()).ToArray();
            return new(states, TimelineBlendCoordinator.CaptureOwnership(group));
        }
        finally
        {
            _busy = false;
        }
    }

    private static void Visit(
        TimelinePlayer player,
        List<TimelinePlayer> group,
        HashSet<TimelinePlayer> visiting,
        HashSet<TimelinePlayer> visited
    )
    {
        ArgumentNullException.ThrowIfNull(player);
        if (visiting.Contains(player))
            throw new InvalidOperationException("Nested timeline cycle cannot be checkpointed.");
        if (!visited.Add(player))
            return;
        visiting.Add(player);
        group.Add(player);
        foreach (var child in player.CheckpointChildren())
            Visit(child, group, visiting, visited);
        visiting.Remove(player);
    }

    /// <summary>
    /// Validate all revisions, bindings, and property owners before writing anything.
    /// Restore never dispatches clip-enter/exit callbacks or advances playback.
    /// Custom restore callbacks must be nonthrowing after successful validation.
    /// Timelines with markers, calls, audio or completion listeners require BeginReplay
    /// so their external-effect policy is explicit.
    /// </summary>
    public void Restore()
    {
        Enter();
        try
        {
            ValidateRestore();
            if (_players.Any(state => state.Player.RequiresReplayPolicy))
                throw new InvalidOperationException(
                    "Timeline has external effects. Use BeginReplay with an explicit event policy."
                );
            RestoreState();
        }
        finally
        {
            _busy = false;
        }
    }

    private void ValidateRestore()
    {
        foreach (var state in _players)
            state.Validate();
        _properties.Validate();
    }

    private void RestoreState()
    {
        var failures = new CallbackFailures();
        foreach (var state in _players)
            state.Restore(ref failures);
        _properties.Restore(ref failures);
        failures.ThrowIfAny();
    }

    private static void Enter()
    {
        if (!ScriptThread.IsCurrent)
            throw new InvalidOperationException("Timeline checkpoints require the script thread.");
        if (_busy)
            throw new InvalidOperationException("Timeline checkpoint operations cannot reenter.");
        _busy = true;
    }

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
        finally
        {
            _busy = false;
        }
    }
}
