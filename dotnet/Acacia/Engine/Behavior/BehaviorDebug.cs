
#nullable enable

using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;

namespace Acacia.Engine.Behavior;

/// <summary>The runtime status of a single behavior-tree node instance, captured for debugging.</summary>
public readonly struct BtNodeStatus
{
    /// <summary>Initializes a new instance of the <see cref="BtNodeStatus"/> struct.</summary>
    public BtNodeStatus(string path, BtNodeKind kind, LayerStatus status)
    {
        BehaviorGuards.RequireName(path, nameof(path));
        BehaviorGuards.RequireBtNodeKind(kind, nameof(kind));
        BehaviorGuards.RequireLayerStatus(status, nameof(status));
        Path = path;
        Kind = kind;
        Status = status;
    }

    /// <summary>Gets a slash-delimited path identifying the node within its region (e.g. <c>"0/1"</c>).</summary>
    public string Path { get; }

    /// <summary>Gets the node kind.</summary>
    public BtNodeKind Kind { get; }

    /// <summary>Gets the node's last-reported status.</summary>
    public LayerStatus Status { get; }
}

/// <summary>An active FSM transition delay timer, captured for debugging.</summary>
public readonly struct ActiveDelayTimer
{
    /// <summary>Initializes a new instance of the <see cref="ActiveDelayTimer"/> struct.</summary>
    public ActiveDelayTimer(string region, string fromState, string toState, float elapsed, float delay)
    {
        BehaviorGuards.RequireName(region, nameof(region));
        BehaviorGuards.RequireName(fromState, nameof(fromState));
        BehaviorGuards.RequireName(toState, nameof(toState));
        BehaviorGuards.RequireDuration(elapsed, nameof(elapsed));
        BehaviorGuards.RequireDuration(delay, nameof(delay));
        Region = region;
        FromState = fromState;
        ToState = toState;
        Elapsed = elapsed;
        Delay = delay;
    }

    /// <summary>Gets the region containing the transition.</summary>
    public string Region { get; }

    /// <summary>Gets the source state of the transition.</summary>
    public string FromState { get; }

    /// <summary>Gets the destination state of the transition.</summary>
    public string ToState { get; }

    /// <summary>Gets the elapsed time accumulated toward the delay.</summary>
    public float Elapsed { get; }

    /// <summary>Gets the delay threshold.</summary>
    public float Delay { get; }
}

/// <summary>Captures a point-in-time snapshot of a <see cref="BehaviorRunner"/> for debugging.</summary>
public sealed class BehaviorSnapshot
{
    /// <summary>Initializes a new instance of the <see cref="BehaviorSnapshot"/> class.</summary>
    public BehaviorSnapshot(
        string? currentState,
        string? previousState,
        LayerStatus status,
        IReadOnlyList<string> activePath,
        IReadOnlyList<BtNodeStatus> nodeStatuses,
        IReadOnlyList<ActiveDelayTimer> activeDelays)
    {
        BehaviorGuards.RequireOptionalName(currentState, nameof(currentState));
        BehaviorGuards.RequireOptionalName(previousState, nameof(previousState));
        BehaviorGuards.RequireLayerStatus(status, nameof(status));
        ArgumentNullException.ThrowIfNull(activePath);
        activePath = BehaviorGuards.CopyNameList(activePath, nameof(activePath));
        nodeStatuses = CopyStructList(nodeStatuses, nameof(nodeStatuses));
        activeDelays = CopyStructList(activeDelays, nameof(activeDelays));
        CurrentState = currentState;
        PreviousState = previousState;
        Status = status;
        ActivePath = activePath;
        NodeStatuses = nodeStatuses;
        ActiveDelays = activeDelays;
    }

    /// <summary>Gets the current state of the root FSM region, or <see langword="null"/>.</summary>
    public string? CurrentState { get; }

    /// <summary>Gets the previous state of the root FSM region, or <see langword="null"/>.</summary>
    public string? PreviousState { get; }

    /// <summary>Gets the root region's reported status.</summary>
    public LayerStatus Status { get; }

    /// <summary>Gets the active path through the graph (region and state/node segments, outermost first).</summary>
    public IReadOnlyList<string> ActivePath { get; }

    /// <summary>Gets the per-node statuses of every instantiated behavior-tree node.</summary>
    public IReadOnlyList<BtNodeStatus> NodeStatuses { get; }

    /// <summary>Gets the currently accumulating FSM transition delay timers.</summary>
    public IReadOnlyList<ActiveDelayTimer> ActiveDelays { get; }

    private static IReadOnlyList<T> CopyStructList<T>(IReadOnlyList<T>? values, string name)
        where T : struct
    {
        ArgumentNullException.ThrowIfNull(values, name);
        if (values.Count == 0)
            return Array.Empty<T>();

        var copy = new T[values.Count];
        for (var i = 0; i < values.Count; i++)
            copy[i] = values[i];
        return Array.AsReadOnly(copy);
    }
}

/// <summary>Represents a single recorded behavior-graph state change.</summary>
/// <remarks>Mirrors the v1 <c>StateChangeRecord</c> with an added <see cref="Region"/>.</remarks>
public readonly struct BehaviorStateChangeRecord
{
    /// <summary>Initializes a new instance of the <see cref="BehaviorStateChangeRecord"/> struct.</summary>
    public BehaviorStateChangeRecord(string region, string? fromState, string toState, int priority, bool wasForced)
    {
        BehaviorGuards.RequireName(region, nameof(region));
        BehaviorGuards.RequireOptionalName(fromState, nameof(fromState));
        BehaviorGuards.RequireName(toState, nameof(toState));
        Region = region;
        FromState = fromState;
        ToState = toState;
        Priority = priority;
        WasForced = wasForced;
    }

    /// <summary>Gets the region that changed state.</summary>
    public string Region { get; }

    /// <summary>Gets the previous state key.</summary>
    public string? FromState { get; }

    /// <summary>Gets the new state key.</summary>
    public string ToState { get; }

    /// <summary>Gets the transition priority.</summary>
    public int Priority { get; }

    /// <summary>Gets a value indicating whether the transition was forced.</summary>
    public bool WasForced { get; }
}

/// <summary>Records behavior-graph state-change history. Mirrors the v1 <c>StateMachineHistoryRecorder</c>.</summary>
public sealed class BehaviorGraphHistoryRecorder
{
    private readonly List<BehaviorStateChangeRecord> _records = new();
    private readonly int _capacity;

    /// <summary>Initializes a new instance of the <see cref="BehaviorGraphHistoryRecorder"/> class.</summary>
    /// <param name="capacity">The maximum number of records to retain.</param>
    public BehaviorGraphHistoryRecorder(int capacity = 64)
    {
        if (capacity <= 0)
        {
            throw new ArgumentOutOfRangeException(nameof(capacity));
        }

        _capacity = capacity;
    }

    /// <summary>Gets the recorded history.</summary>
    public IReadOnlyList<BehaviorStateChangeRecord> Records =>
        new ReadOnlyCollection<BehaviorStateChangeRecord>(_records);

    /// <summary>Records a state change.</summary>
    public void Record(BehaviorStateChangeRecord record)
    {
        _records.Add(record);
        while (_records.Count > _capacity)
        {
            _records.RemoveAt(0);
        }
    }

    /// <summary>Clears the recorded history.</summary>
    public void Clear() => _records.Clear();
}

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
        runner.OnStateChanged += (_, e) => recorder.Record(
            new BehaviorStateChangeRecord(e.Region, e.FromState, e.ToState, e.TransitionPriority, e.WasForced));
        return recorder;
    }

    /// <summary>Returns the records held by the supplied recorder.</summary>
    public static IReadOnlyList<BehaviorStateChangeRecord> GetHistory(BehaviorGraphHistoryRecorder recorder)
    {
        ArgumentNullException.ThrowIfNull(recorder);
        return recorder.Records;
    }
}
