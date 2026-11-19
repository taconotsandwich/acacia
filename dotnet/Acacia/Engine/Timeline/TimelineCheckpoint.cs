namespace Acacia.Engine.Timeline;

/// <summary>
/// An in-process checkpoint of a group of timeline players, including their nested
/// players. Capture after all timeline posts have been flushed; restore between
/// ticks on the script thread. Not a serialized save or a whole-game rollback.
/// </summary>
public sealed partial class TimelineCheckpoint
{
    private readonly TimelinePlayer.CheckpointState[] _players;
    private readonly TimelineBlendCoordinator.CheckpointOwnership _properties;
    [ThreadStatic] private static bool t_busy;

    private TimelineCheckpoint(TimelinePlayer.CheckpointState[] players,
        TimelineBlendCoordinator.CheckpointOwnership properties)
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
            if (players.Length == 0) throw new ArgumentException("At least one player is required.", nameof(players));
            var group = new List<TimelinePlayer>();
            var visiting = new HashSet<TimelinePlayer>(ReferenceEqualityComparer.Instance);
            var visited = new HashSet<TimelinePlayer>(ReferenceEqualityComparer.Instance);
            foreach (var player in players) Visit(player, group, visiting, visited);
            var states = group.Select(player => player.CaptureTimelineState()).ToArray();
            return new(states, TimelineBlendCoordinator.CaptureOwnership(group));
        }
        finally { t_busy = false; }
    }

    private static void Visit(TimelinePlayer player, List<TimelinePlayer> group,
        HashSet<TimelinePlayer> visiting, HashSet<TimelinePlayer> visited)
    {
        ArgumentNullException.ThrowIfNull(player);
        if (visiting.Contains(player)) throw new InvalidOperationException("Nested timeline cycle cannot be checkpointed.");
        if (!visited.Add(player)) return;
        visiting.Add(player);
        group.Add(player);
        foreach (var child in player.CheckpointChildren()) Visit(child, group, visiting, visited);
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
                throw new InvalidOperationException("Timeline has external effects. Use BeginReplay with an explicit event policy.");
            RestoreState();
        }
        finally { t_busy = false; }
    }

    private void ValidateRestore()
    {
        foreach (var state in _players) state.Validate();
        _properties.Validate();
    }

    private void RestoreState()
    {
        var failures = new CallbackFailures();
        foreach (var state in _players) state.Restore(ref failures);
        _properties.Restore(ref failures);
        failures.ThrowIfAny();
    }

    private static void Enter()
    {
        if (!ScriptThread.IsCurrent) throw new InvalidOperationException("Timeline checkpoints require the script thread.");
        if (t_busy) throw new InvalidOperationException("Timeline checkpoint operations cannot reenter.");
        t_busy = true;
    }
}

/// <summary>Explicit opt-in for a binder whose state can be checkpointed without firing lifecycle effects.</summary>
public interface ITimelineCheckpointBinder
{
    ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context);
}

/// <summary>
/// Opaque in-process binder state. Validate must not mutate; Restore must not fire
/// gameplay callbacks and must not throw after validation. Never serialize live handles.
/// </summary>
public interface ITimelineTrackCheckpoint
{
    void Validate(TimelineEvaluationContext context);
    void Restore(TimelineEvaluationContext context);
}

public static class TimelineTrackCheckpoint
{
    /// <summary>For binders with no mutable lifecycle state or effects beyond coordinated property writes.</summary>
    public static ITimelineTrackCheckpoint Stateless { get; } = new Empty();
    private sealed class Empty : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context) { }
        public void Restore(TimelineEvaluationContext context) { }
    }
}
