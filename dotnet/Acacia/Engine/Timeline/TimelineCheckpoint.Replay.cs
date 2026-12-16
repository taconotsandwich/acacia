namespace Acacia.Engine.Timeline;

internal sealed partial class TimelineCheckpoint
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
        finally
        {
            _busy = false;
        }
    }
}
