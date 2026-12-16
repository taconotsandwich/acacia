#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Provides debugging utilities for behavior graphs. Mirrors the v1 <c>StateMachineDebug</c>.</summary>
public static class BehaviorGraphDebug
{
    /// <summary>Captures a snapshot of the supplied runner.</summary>
    public static BehaviorSnapshot Capture(BehaviorRunner runner)
    {
        ArgumentNullException.ThrowIfNull(runner);
        return runner.CaptureSnapshot();
    }

    /// <summary>Attaches a history recorder to the runner's state-change event.</summary>
    /// <returns>The attached recorder, for convenience.</returns>
    public static BehaviorGraphHistoryRecorder AttachHistoryRecorder(BehaviorRunner runner, int capacity = 64)
    {
        ArgumentNullException.ThrowIfNull(runner);
        var recorder = new BehaviorGraphHistoryRecorder(capacity);
        runner.OnStateChanged += (_, e) =>
            recorder.Record(
                new BehaviorStateChangeRecord(e.Region, e.FromState, e.ToState, e.TransitionPriority, e.WasForced)
            );
        return recorder;
    }

    /// <summary>Returns the records held by the supplied recorder.</summary>
    public static IReadOnlyList<BehaviorStateChangeRecord> GetHistory(BehaviorGraphHistoryRecorder recorder)
    {
        ArgumentNullException.ThrowIfNull(recorder);
        return recorder.Records;
    }
}
