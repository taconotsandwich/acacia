
#nullable enable


namespace Acacia.Engine.Behavior;

/// <summary>
/// Ergonomic in-memory builder for a <see cref="BehaviorGraphDescriptor"/>. Construct regions with
/// <see cref="Fsm"/> / <see cref="Bt"/>, populate them through the returned region builders, then
/// call <see cref="Build"/>. The produced descriptor is pure data.
/// </summary>
public sealed class GraphBuilder
{
    private readonly List<RegionBuilder> _regions = new();
    private readonly HashSet<string> _regionNames = new(StringComparer.Ordinal);
    private string? _rootRegion;

    /// <summary>Gets or sets what an execution does when the root reaches a terminal status.</summary>
    public RootCompletion RootCompletion { get; set; } = RootCompletion.Repeat;

    /// <summary>Begins an FSM region.</summary>
    /// <param name="name">The unique region name.</param>
    /// <param name="initial">The initial state name.</param>
    /// <param name="root">Whether this region is the graph root.</param>
    /// <returns>A builder for configuring states and transitions.</returns>
    public FsmRegionBuilder Fsm(string name, string initial, bool root = false)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        BehaviorGuards.RequireName(initial, nameof(initial));
        AddRegionName(name);
        var builder = new FsmRegionBuilder(name, initial);
        _regions.Add(builder);
        if (root)
        {
            SetRoot(name);
        }

        return builder;
    }

    /// <summary>Begins a behavior-tree region.</summary>
    /// <param name="name">The unique region name.</param>
    /// <param name="root">Whether this region is the graph root.</param>
    /// <returns>A builder for setting the BT root node.</returns>
    public BtRegionBuilder Bt(string name, bool root = false)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        AddRegionName(name);
        var builder = new BtRegionBuilder(name);
        _regions.Add(builder);
        if (root)
        {
            SetRoot(name);
        }

        return builder;
    }

    /// <summary>Builds the immutable graph descriptor.</summary>
    /// <exception cref="InvalidOperationException">No region was marked as root.</exception>
    public BehaviorGraphDescriptor Build()
    {
        if (_rootRegion is null)
        {
            throw new InvalidOperationException("No root region was specified; mark one region with root: true.");
        }

        var regions = new List<RegionDescriptor>(_regions.Count);
        foreach (var region in _regions)
        {
            regions.Add(region.BuildRegion());
        }

        return new BehaviorGraphDescriptor(_rootRegion, regions, RootCompletion);
    }

    private void SetRoot(string name)
    {
        if (_rootRegion is not null)
        {
            throw new InvalidOperationException($"Root region already set to '{_rootRegion}'.");
        }

        _rootRegion = name;
    }

    private void AddRegionName(string name)
    {
        if (!_regionNames.Add(name))
            throw new ArgumentException($"Region '{name}' is already declared.", nameof(name));
    }
}

/// <summary>
/// A static DSL for constructing <see cref="BtNode"/> trees. Intended to be imported statically
/// (<c>using static Acacia.Engine.Behavior.Bt;</c>) for terse tree literals in code and tests.
/// </summary>
public static class Bt
{
    /// <summary>Creates a Sequence composite (run children left-to-right, fail-fast).</summary>
    public static BtNode Sequence(params BtNode[] children) =>
        new(BtNodeKind.Sequence, RequireChildren(children, nameof(Sequence)));

    /// <summary>Creates a Selector composite (run children left-to-right, succeed-fast).</summary>
    public static BtNode Selector(params BtNode[] children) =>
        new(BtNodeKind.Selector, RequireChildren(children, nameof(Selector)));

    /// <summary>Creates a Parallel composite ticking all children each tick.</summary>
    public static BtNode Parallel(ParallelPolicy policy, params BtNode[] children) =>
        new(BtNodeKind.Parallel, RequireChildren(children, nameof(Parallel)), parallelPolicy: RequireParallelPolicy(policy));

    /// <summary>Creates an Invert decorator (swaps Success/Failure; Running passes through).</summary>
    public static BtNode Invert(BtNode child) =>
        new(BtNodeKind.Invert, new[] { RequireChild(child, nameof(Invert)) });

    /// <summary>Creates a Repeat decorator (-1 repeats forever).</summary>
    public static BtNode Repeat(BtNode child, int count = -1) =>
        new(BtNodeKind.Repeat, new[] { RequireChild(child, nameof(Repeat)) }, repeatCount: RequireRepeatCount(count));

    /// <summary>Creates a Cooldown decorator (Failure until <paramref name="seconds"/> elapse since last completion).</summary>
    public static BtNode Cooldown(float seconds, BtNode child) =>
        new(BtNodeKind.Cooldown, new[] { RequireChild(child, nameof(Cooldown)) }, seconds: BehaviorGuards.RequireDuration(seconds, nameof(seconds)));

    /// <summary>Creates a Timeout decorator (Failure if the child exceeds <paramref name="seconds"/>).</summary>
    public static BtNode Timeout(float seconds, BtNode child) =>
        new(BtNodeKind.Timeout, new[] { RequireChild(child, nameof(Timeout)) }, seconds: BehaviorGuards.RequireDuration(seconds, nameof(seconds)));

    /// <summary>Creates a Guard decorator (re-checks <paramref name="conditionName"/> each tick).</summary>
    public static BtNode Guard(string conditionName, BtNode child, AbortPolicy abort = AbortPolicy.None) =>
        new(
            BtNodeKind.Guard,
            new[] { RequireChild(child, nameof(Guard)) },
            leafName: RequireName(conditionName, nameof(conditionName)),
            abortPolicy: RequireAbortPolicy(abort));

    /// <summary>Creates a Wait leaf (Success after <paramref name="seconds"/>).</summary>
    public static BtNode Wait(float seconds) => new(BtNodeKind.Wait, seconds: BehaviorGuards.RequireDuration(seconds, nameof(seconds)));

    /// <summary>Creates a Task leaf referencing a named task delegate.</summary>
    public static BtNode Task(string taskName) =>
        new(BtNodeKind.Task, leafName: RequireName(taskName, nameof(taskName)));

    /// <summary>Creates a Task leaf that runs a registered task type with typed configuration.</summary>
    /// <param name="taskType">The stable identifier the task type declared with <see cref="BehaviorTaskTypeAttribute"/>.</param>
    /// <param name="config">The node's configuration values; <see cref="BehaviorTaskConfig.Empty"/> when it has none.</param>
    public static BtNode Task(string taskType, BehaviorTaskConfig config) =>
        new(
            BtNodeKind.Task,
            leafName: RequireName(taskType, nameof(taskType)),
            taskConfig: config ?? throw new ArgumentNullException(nameof(config)));

    /// <summary>Creates a Condition leaf referencing a named condition (true→Success, false→Failure).</summary>
    public static BtNode Condition(string conditionName) =>
        new(BtNodeKind.Condition, leafName: RequireName(conditionName, nameof(conditionName)));

    /// <summary>Creates a Run leaf that ticks a named sub-region.</summary>
    public static BtNode Run(string regionName) =>
        new(BtNodeKind.Run, leafName: RequireName(regionName, nameof(regionName)));

    private static IReadOnlyList<BtNode> RequireChildren(BtNode[] children, string op)
    {
        ArgumentNullException.ThrowIfNull(children);
        if (children.Length == 0)
        {
            throw new ArgumentException($"{op} requires at least one child.", nameof(children));
        }

        foreach (var child in children)
        {
            if (child is null)
            {
                throw new ArgumentException($"{op} child cannot be null.", nameof(children));
            }
        }

        return children;
    }

    private static BtNode RequireChild(BtNode child, string op) =>
        child ?? throw new ArgumentNullException(nameof(child), $"{op} requires a child.");

    private static string RequireName(string value, string name)
    {
        BehaviorGuards.RequireName(value, name);
        return value;
    }

    private static ParallelPolicy RequireParallelPolicy(ParallelPolicy value)
    {
        BehaviorGuards.RequireParallelPolicy(value, nameof(value));
        return value;
    }

    private static AbortPolicy RequireAbortPolicy(AbortPolicy value)
    {
        BehaviorGuards.RequireAbortPolicy(value, nameof(value));
        return value;
    }

    private static int RequireRepeatCount(int value)
    {
        if (value < -1 || value == 0)
            throw new ArgumentOutOfRangeException(nameof(value), value, "Repeat count must be -1 or greater than zero.");
        return value;
    }
}
