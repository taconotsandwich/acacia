#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Captures a point-in-time snapshot of a <see cref="BehaviorRunner"/> for debugging.</summary>
internal sealed class BehaviorSnapshot
{
    /// <summary>Initializes a new instance of the <see cref="BehaviorSnapshot"/> class.</summary>
    public BehaviorSnapshot(
        string? currentState,
        string? previousState,
        LayerStatus status,
        IReadOnlyList<string> activePath,
        IReadOnlyList<BtNodeStatus> nodeStatuses,
        IReadOnlyList<ActiveDelayTimer> activeDelays
    )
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
