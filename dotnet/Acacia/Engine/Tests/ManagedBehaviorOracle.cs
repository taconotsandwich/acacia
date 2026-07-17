#nullable enable

using System;
using System.Collections.Generic;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

/// <summary>
/// Test-only managed parity oracle for the behavior runtime. It preserves the former managed
/// state-machine and behavior-tree interpreter so native execution can be checked against its
/// established semantics without exposing a production compatibility API.
/// </summary>
internal sealed partial class ManagedBehaviorOracle
{
    private BehaviorGraphDescriptor _descriptor;
    private readonly LeafTable _leaves;
    private RegionRuntime _rootRuntime;
    private string? _activeLeafName;
    private bool _activeLeafJustEntered;

    /// <summary>Initializes a test parity oracle for the supplied graph and leaves.</summary>
    public ManagedBehaviorOracle(BehaviorGraphDescriptor descriptor, LeafTable leaves)
    {
        _descriptor = descriptor ?? throw new ArgumentNullException(nameof(descriptor));
        _leaves = leaves ?? throw new ArgumentNullException(nameof(leaves));
        Validate(descriptor, leaves);
        _rootRuntime = BuildRegionRuntime(descriptor.RootRegion);
    }

    /// <summary>Raised after any FSM region within the oracle transitions between states.</summary>
    public event EventHandler<StateChangedEventArgs>? OnStateChanged;

    /// <summary>Invoked when a running leaf or subtree is torn down before completing.</summary>
    public event Action<string>? OnLeafAbort;

    /// <summary>Gets the current state of the root FSM region.</summary>
    public string? CurrentState => (_rootRuntime as FsmRegionRuntime)?.CurrentState;

    /// <summary>Gets the previous state of the root FSM region.</summary>
    public string? PreviousState => (_rootRuntime as FsmRegionRuntime)?.PreviousState;

    /// <summary>Gets the root region's most recently reported status.</summary>
    public LayerStatus Status { get; private set; } = LayerStatus.Running;

    /// <summary>Gets whether the leaf currently being ticked became active this tick.</summary>
    public bool LeafJustEntered => _activeLeafJustEntered;

    /// <summary>Gets the descriptor currently being executed by the test parity oracle.</summary>
    public BehaviorGraphDescriptor Descriptor => _descriptor;

    /// <summary>Drives the test parity oracle by one tick.</summary>
    public void Tick(float dt)
    {
        BehaviorGuards.RequireDeltaTime(dt, nameof(dt));
        Status = _rootRuntime.Tick(dt);
        BehaviorGuards.RequireLayerStatus(Status, nameof(Status));
    }

    /// <summary>Forces the root FSM region to the specified state.</summary>
    public void ForceState(string state) => ForceState(_descriptor.RootRegion, state);

    /// <summary>Forces a named FSM region to the specified state.</summary>
    public void ForceState(string region, string state)
    {
        BehaviorGuards.RequireName(region, nameof(region));
        BehaviorGuards.RequireName(state, nameof(state));

        var target = FindFsmRegion(_rootRuntime, region)
            ?? throw new ArgumentException($"No active FSM region named '{region}'.", nameof(region));
        target.ForceState(state);
    }

    /// <summary>Resets the test parity oracle to its uninitialized state.</summary>
    public void Reset()
    {
        _rootRuntime.Abort();
        _rootRuntime = BuildRegionRuntime(_descriptor.RootRegion);
        Status = LayerStatus.Running;
    }

    /// <summary>Replaces the graph while preserving the former managed swap semantics.</summary>
    public bool SwapGraph(BehaviorGraphDescriptor descriptor, bool preserveState = false)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        Validate(descriptor, _leaves);

        var previousRootState = (_rootRuntime as FsmRegionRuntime)?.CurrentState;

        _rootRuntime.Abort();
        _descriptor = descriptor;
        _rootRuntime = BuildRegionRuntime(descriptor.RootRegion);
        Status = LayerStatus.Running;

        if (preserveState
            && previousRootState is not null
            && _rootRuntime is FsmRegionRuntime fsm
            && fsm.HasState(previousRootState))
        {
            fsm.ForceState(previousRootState);
        }

        return true;
    }

    /// <summary>Captures a debugging snapshot from the test parity oracle.</summary>
    public BehaviorSnapshot CaptureSnapshot()
    {
        var path = new List<string>();
        var nodeStatuses = new List<BtNodeStatus>();
        var delays = new List<ActiveDelayTimer>();
        _rootRuntime.Capture(path, nodeStatuses, delays);

        var fsm = _rootRuntime as FsmRegionRuntime;
        return new BehaviorSnapshot(
            fsm?.CurrentState,
            fsm?.PreviousState,
            Status,
            path,
            nodeStatuses,
            delays);
    }

    private void RaiseStateChanged(string region, string? from, string to, int priority, bool forced) =>
        OnStateChanged?.Invoke(this, new StateChangedEventArgs(region, from, to, priority, forced));

    private void RaiseLeafAbort(string leaf) => OnLeafAbort?.Invoke(leaf);

    private static FsmRegionRuntime? FindFsmRegion(RegionRuntime runtime, string region)
    {
        if (runtime is FsmRegionRuntime fsm)
        {
            if (string.Equals(fsm.RegionName, region, StringComparison.Ordinal))
            {
                return fsm;
            }

            var bodyRuntime = fsm.ActiveBodyRuntime;
            if (bodyRuntime is not null)
            {
                return FindFsmRegion(bodyRuntime, region);
            }
        }

        return null;
    }

    private static void Validate(BehaviorGraphDescriptor descriptor, LeafTable leaves)
    {
        BehaviorGraphShapeValidator.Validate(descriptor);

        foreach (var region in descriptor.Regions)
        {
            if (region.Kind == RegionKind.Fsm)
            {
                ValidateFsmRegion(descriptor, leaves, region);
            }
            else
            {
                if (region.Root is null)
                {
                    throw new ArgumentException($"Behavior-tree region '{region.Name}' has no root node.");
                }

                ValidateBtNode(descriptor, leaves, region, region.Root);
            }
        }
    }

    private static void ValidateFsmRegion(
        BehaviorGraphDescriptor descriptor,
        LeafTable leaves,
        RegionDescriptor region)
    {
        var stateNames = new HashSet<string>(StringComparer.Ordinal);
        foreach (var state in region.States)
        {
            if (!stateNames.Add(state.Name))
            {
                throw new ArgumentException(
                    $"State '{state.Name}' is declared more than once in region '{region.Name}'.");
            }
        }

        if (region.InitialState is null || !stateNames.Contains(region.InitialState))
        {
            throw new ArgumentException(
                $"FSM region '{region.Name}' has missing or unknown initial state '{region.InitialState}'.");
        }

        foreach (var state in region.States)
        {
            ValidateActions(leaves, region, state.OnEnter);
            ValidateActions(leaves, region, state.OnUpdate);
            ValidateActions(leaves, region, state.OnExit);

            if (state.Body is not null && !descriptor.TryGetRegion(state.Body, out _))
            {
                throw new ArgumentException(
                    $"State '{state.Name}' in region '{region.Name}' references unknown body region '{state.Body}'.");
            }
        }

        foreach (var transition in region.Transitions)
        {
            if (!transition.IsAnyState && !stateNames.Contains(transition.From))
            {
                throw new ArgumentException(
                    $"Transition in region '{region.Name}' has unknown source state '{transition.From}'.");
            }

            if (!stateNames.Contains(transition.To))
            {
                throw new ArgumentException(
                    $"Transition in region '{region.Name}' has unknown destination state '{transition.To}'.");
            }

            if (transition.Condition is not null && !leaves.HasCondition(transition.Condition))
            {
                throw new ArgumentException(
                    $"Transition in region '{region.Name}' references unknown condition '{transition.Condition}'.");
            }

            if (transition.Guard is not null && !leaves.HasCondition(transition.Guard))
            {
                throw new ArgumentException(
                    $"Transition in region '{region.Name}' references unknown guard condition '{transition.Guard}'.");
            }
        }
    }

    private static void ValidateActions(
        LeafTable leaves,
        RegionDescriptor region,
        IReadOnlyList<string> actions)
    {
        foreach (var action in actions)
        {
            if (!leaves.HasAction(action))
            {
                throw new ArgumentException(
                    $"Region '{region.Name}' references unknown action '{action}'.");
            }
        }
    }

    private static void ValidateBtNode(
        BehaviorGraphDescriptor descriptor,
        LeafTable leaves,
        RegionDescriptor region,
        BtNode node)
    {
        switch (node.Kind)
        {
            case BtNodeKind.Task:
                if (node.LeafName is null || !leaves.HasTask(node.LeafName))
                {
                    throw new ArgumentException(
                        $"BT region '{region.Name}' references unknown task '{node.LeafName}'.");
                }

                break;
            case BtNodeKind.Condition:
                if (node.LeafName is null || !leaves.HasCondition(node.LeafName))
                {
                    throw new ArgumentException(
                        $"BT region '{region.Name}' references unknown condition '{node.LeafName}'.");
                }

                break;
            case BtNodeKind.Guard:
                if (node.LeafName is null || !leaves.HasCondition(node.LeafName))
                {
                    throw new ArgumentException(
                        $"BT region '{region.Name}' guard references unknown condition '{node.LeafName}'.");
                }

                break;
            case BtNodeKind.Run:
                if (node.LeafName is null || !descriptor.TryGetRegion(node.LeafName, out _))
                {
                    throw new ArgumentException(
                        $"BT region '{region.Name}' Run references unknown region '{node.LeafName}'.");
                }

                break;
            default:
                break;
        }

        foreach (var child in node.Children)
        {
            ValidateBtNode(descriptor, leaves, region, child);
        }
    }

    private RegionRuntime BuildRegionRuntime(string regionName)
    {
        if (!_descriptor.TryGetRegion(regionName, out var region))
        {
            throw new ArgumentException($"Unknown region '{regionName}'.");
        }

        return region.Kind == RegionKind.Fsm
            ? new FsmRegionRuntime(this, region)
            : new BtRegionRuntime(this, region);
    }

    private abstract class RegionRuntime
    {
        protected RegionRuntime(ManagedBehaviorOracle runner, RegionDescriptor descriptor)
        {
            Runner = runner;
            Descriptor = descriptor;
        }

        protected ManagedBehaviorOracle Runner { get; }

        protected RegionDescriptor Descriptor { get; }

        public string RegionName => Descriptor.Name;

        public abstract LayerStatus Tick(float dt);

        public abstract void Abort();

        public abstract void Capture(
            List<string> path,
            List<BtNodeStatus> nodeStatuses,
            List<ActiveDelayTimer> delays);
    }
}
