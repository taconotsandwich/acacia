namespace Acacia.Engine.Timeline;

/// <summary>How gameplay notifications behave during explicit timeline resimulation.</summary>
internal enum TimelineReplayPolicy
{
    /// <summary>
    /// Advance event bookkeeping without dispatching markers, zero-duration calls or completion callbacks.
    /// </summary>
    SuppressEvents,

    /// <summary>
    /// Dispatch again. The caller must restore external gameplay state or make its effects idempotent.
    /// </summary>
    DispatchEvents,
}
