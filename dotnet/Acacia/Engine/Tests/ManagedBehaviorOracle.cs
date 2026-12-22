#nullable enable

using System.Runtime.ExceptionServices;
using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;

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
    private ExecutionId _activeLeafExecution;
    private ulong _nextExecution = 1;
    private ulong _graphRevision = 1;
    private ExitCause _teardownCause = ExitCause.Preempted;
    private List<Exception>? _exitFailures;
    private readonly BehaviorTaskActivations _activations = new();
    private Dictionary<LeafRequirement, Func<BehaviorTask>> _taskFactories;

    /// <summary>Initializes a test parity oracle for the supplied graph and leaves.</summary>
    public ManagedBehaviorOracle(BehaviorGraphDescriptor descriptor, LeafTable leaves)
    {
        _descriptor = descriptor ?? throw new ArgumentNullException(nameof(descriptor));
        _leaves = leaves ?? throw new ArgumentNullException(nameof(leaves));
        Validate(descriptor, leaves);
        _taskFactories = BindTaskTypes(descriptor, leaves);
        _rootRuntime = BuildRegionRuntime(descriptor.RootRegion);
    }

    /// <summary>Gets the entity typed tasks see as their owner.</summary>
    public Entity Owner { get; init; }

    /// <summary>Gets the blackboard typed tasks share across activations.</summary>
    public Blackboard Blackboard { get; } = new();

    /// <summary>Raised after any FSM region within the oracle transitions between states.</summary>
    public event EventHandler<StateChangedEventArgs>? OnStateChanged;

    /// <summary>Raised once for every task that started, when that activation ends.</summary>
    public event EventHandler<TaskExitEventArgs>? OnTaskExit;

    /// <summary>Gets the current state of the root FSM region.</summary>
    public string? CurrentState => (_rootRuntime as FsmRegionRuntime)?.CurrentState;

    /// <summary>Gets the previous state of the root FSM region.</summary>
    public string? PreviousState => (_rootRuntime as FsmRegionRuntime)?.PreviousState;

    /// <summary>Gets the root region's most recently reported status.</summary>
    public LayerStatus Status { get; private set; } = LayerStatus.Running;

    /// <summary>Gets whether the leaf currently being ticked became active this tick.</summary>
    public bool LeafJustEntered => _activeLeafJustEntered;

    /// <summary>Gets the activation the leaf currently being invoked runs for.</summary>
    public ExecutionId LeafExecution => _activeLeafExecution;

    /// <summary>Gets whether the execution can still advance.</summary>
    public ExecutionPhase Phase { get; private set; }

    /// <summary>Gets whether ticks are frozen.</summary>
    public bool IsPaused { get; private set; }

    /// <summary>Gets the descriptor currently being executed by the test parity oracle.</summary>
    public BehaviorGraphDescriptor Descriptor => _descriptor;

    /// <summary>Records the name of every task ended before it reported a terminal status.</summary>
    internal void CollectAborts(List<string> aborted) =>
        OnTaskExit += (_, e) =>
        {
            if (e.Cause != ExitCause.Completed)
            {
                aborted.Add(e.Task);
            }
        };

    /// <summary>Freezes the execution.</summary>
    public void Pause() => IsPaused = true;

    /// <summary>Continues the same execution.</summary>
    public void Resume() => IsPaused = false;

    /// <summary>Ends every activation and stops the execution.</summary>
    public void Stop(ExitCause cause = ExitCause.Cancelled)
    {
        if (cause is not (ExitCause.Cancelled or ExitCause.Disabled))
        {
            throw new ArgumentOutOfRangeException(nameof(cause), cause, "Unsupported stop cause.");
        }

        if (Phase != ExecutionPhase.Active)
        {
            return;
        }

        Operate(() =>
        {
            TearDown(cause);
            Phase = ExecutionPhase.Stopped;
        });
    }

    /// <summary>Retires the owner: activations end without reaching anything but their tasks.</summary>
    public void ReleaseOwner()
    {
        if (Phase != ExecutionPhase.Active)
        {
            return;
        }

        Operate(() =>
        {
            _activations.ExitAll(ExitCause.OwnerLost, execution => TaskContext(execution, 0f), HoldExitFailure);
            Phase = ExecutionPhase.Stopped;
        });
    }

    /// <summary>Forces the root FSM region to the specified state.</summary>
    public void ForceState(string state) => ForceState(_descriptor.RootRegion, state);

    /// <summary>Forces a named FSM region to the specified state.</summary>
    public void ForceState(string region, string state)
    {
        BehaviorGuards.RequireName(region, nameof(region));
        BehaviorGuards.RequireName(state, nameof(state));
        if (Phase != ExecutionPhase.Active)
        {
            throw new InvalidOperationException("The behavior execution is not active.");
        }

        var targets = new List<FsmRegionRuntime>();
        CollectFsmRegions(_rootRuntime, region, targets);
        if (targets.Count == 0)
        {
            throw new ArgumentException($"No active FSM region named '{region}'.", nameof(region));
        }

        if (targets.Count > 1)
        {
            throw new ArgumentException($"FSM region '{region}' is active more than once.", nameof(region));
        }

        Operate(() => targets[0].ForceState(state));
    }

    /// <summary>Resets the test parity oracle to its uninitialized state.</summary>
    public void Reset() =>
        Operate(() =>
        {
            TearDown(ExitCause.Reset);
            _pendingDelta = 0f;
            _rootRuntime = BuildRegionRuntime(_descriptor.RootRegion);
            Status = LayerStatus.Running;
            Phase = ExecutionPhase.Active;
        });

    /// <summary>Replaces the graph while preserving the former managed swap semantics.</summary>
    public bool SwapGraph(BehaviorGraphDescriptor descriptor, bool preserveState = false)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        Validate(descriptor, _leaves);
        var taskFactories = BindTaskTypes(descriptor, _leaves);

        var previousRootState = (_rootRuntime as FsmRegionRuntime)?.CurrentState;

        Operate(() =>
        {
            TearDown(ExitCause.Replaced);
            _pendingDelta = 0f;
            _descriptor = descriptor;
            _taskFactories = taskFactories;
            _graphRevision++;
            _rootRuntime = BuildRegionRuntime(descriptor.RootRegion);
            Status = LayerStatus.Running;
            Phase = ExecutionPhase.Active;

            if (
                preserveState
                && previousRootState is not null
                && _rootRuntime is FsmRegionRuntime fsm
                && fsm.HasState(previousRootState)
            )
            {
                fsm.ForceState(previousRootState);
            }
        });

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
        return new BehaviorSnapshot(fsm?.CurrentState, fsm?.PreviousState, Status, path, nodeStatuses, delays);
    }

    private void RaiseStateChanged(
        string region,
        string? from,
        string to,
        int priority,
        bool forced,
        ExecutionId execution
    ) => OnStateChanged?.Invoke(this, new StateChangedEventArgs(region, from, to, priority, forced, execution));

    private void RaiseTaskExit(string task, ExecutionId execution, LayerStatus status, ExitCause cause)
    {
        try
        {
            _activations.Exit(TaskContext(execution, 0f), cause);
        }
        catch (Exception failure)
        {
            HoldExitFailure(failure);
        }

        try
        {
            OnTaskExit?.Invoke(this, new TaskExitEventArgs(task, execution, status, cause, _graphRevision));
        }
        catch (Exception failure)
        {
            HoldExitFailure(failure);
        }
    }

    private BehaviorTaskContext TaskContext(ExecutionId execution, float deltaTime) =>
        new(Owner, execution, deltaTime, Blackboard);

    private Dictionary<LeafRequirement, Func<BehaviorTask>> BindTaskTypes(
        BehaviorGraphDescriptor descriptor,
        LeafTable leaves
    )
    {
        var factories = new Dictionary<LeafRequirement, Func<BehaviorTask>>();
        foreach (
            BehaviorLeafBinding binding in BehaviorGraphBinding.BindLeaves(
                new BehaviorGraphAsset(descriptor),
                leaves,
                GetType()
            )
        )
        {
            if (binding.TaskFactory is { } factory)
            {
                factories[binding.Requirement] = factory;
            }
        }

        return factories;
    }

    private void HoldExitFailure(Exception failure) => (_exitFailures ??= new List<Exception>()).Add(failure);

    private ExecutionId NextExecution()
    {
        var execution = new ExecutionId(_nextExecution++);
        _liveExecutions.Add(execution);
        return execution;
    }

    private void EndExecution(ExecutionId execution) => _liveExecutions.Remove(execution);

    private void TearDown(ExitCause cause)
    {
        _teardownCause = cause;
        try
        {
            _rootRuntime.Abort();
        }
        finally
        {
            _teardownCause = ExitCause.Preempted;
        }
    }

    private void Operate(Action operation)
    {
        try
        {
            operation();
        }
        catch (Exception failure) when (_exitFailures is not null)
        {
            _exitFailures.Add(failure);
        }

        List<Exception>? failures = _exitFailures;
        _exitFailures = null;
        if (failures is null)
        {
            return;
        }

        if (failures.Count == 1)
        {
            ExceptionDispatchInfo.Capture(failures[0]).Throw();
        }

        throw new AggregateException("Behavior exit callbacks failed.", failures);
    }

    private static void CollectFsmRegions(RegionRuntime runtime, string region, List<FsmRegionRuntime> found)
    {
        if (runtime is FsmRegionRuntime fsm && string.Equals(fsm.RegionName, region, StringComparison.Ordinal))
        {
            found.Add(fsm);
        }

        foreach (var child in runtime.ActiveChildren())
        {
            CollectFsmRegions(child, region, found);
        }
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

    private static void ValidateFsmRegion(BehaviorGraphDescriptor descriptor, LeafTable leaves, RegionDescriptor region)
    {
        var stateNames = new HashSet<string>(StringComparer.Ordinal);
        foreach (var state in region.States)
        {
            if (!stateNames.Add(state.Name))
            {
                throw new ArgumentException(
                    $"State '{state.Name}' is declared more than once in region '{region.Name}'."
                );
            }
        }

        if (region.InitialState is null || !stateNames.Contains(region.InitialState))
        {
            throw new ArgumentException(
                $"FSM region '{region.Name}' has missing or unknown initial state '{region.InitialState}'."
            );
        }

        foreach (var state in region.States)
        {
            ValidateActions(leaves, region, state.OnEnter);
            ValidateActions(leaves, region, state.OnUpdate);
            ValidateActions(leaves, region, state.OnExit);

            if (state.Body is not null && !descriptor.TryGetRegion(state.Body, out _))
            {
                throw new ArgumentException(
                    $"State '{state.Name}' in region '{region.Name}' references unknown body region '{state.Body}'."
                );
            }
        }

        foreach (var transition in region.Transitions)
        {
            if (!transition.IsAnyState && !stateNames.Contains(transition.From))
            {
                throw new ArgumentException(
                    $"Transition in region '{region.Name}' has unknown source state '{transition.From}'."
                );
            }

            if (!stateNames.Contains(transition.To))
            {
                throw new ArgumentException(
                    $"Transition in region '{region.Name}' has unknown destination state '{transition.To}'."
                );
            }

            if (transition.Condition is not null && !leaves.HasCondition(transition.Condition))
            {
                throw new ArgumentException(
                    $"Transition in region '{region.Name}' references unknown condition '{transition.Condition}'."
                );
            }

            if (transition.Guard is not null && !leaves.HasCondition(transition.Guard))
            {
                throw new ArgumentException(
                    $"Transition in region '{region.Name}' references unknown guard condition '{transition.Guard}'."
                );
            }
        }
    }

    private static void ValidateActions(LeafTable leaves, RegionDescriptor region, IReadOnlyList<string> actions)
    {
        foreach (var action in actions)
        {
            if (!leaves.HasAction(action))
            {
                throw new ArgumentException($"Region '{region.Name}' references unknown action '{action}'.");
            }
        }
    }

    private static void ValidateBtNode(
        BehaviorGraphDescriptor descriptor,
        LeafTable leaves,
        RegionDescriptor region,
        BtNode node
    )
    {
        switch (node.Kind)
        {
            case BtNodeKind.Task:
                if (node.LeafName is null || (node.TaskConfig is null && !leaves.HasTask(node.LeafName)))
                {
                    throw new ArgumentException(
                        $"BT region '{region.Name}' references unknown task '{node.LeafName}'."
                    );
                }

                break;
            case BtNodeKind.Condition:
                if (node.LeafName is null || !leaves.HasCondition(node.LeafName))
                {
                    throw new ArgumentException(
                        $"BT region '{region.Name}' references unknown condition '{node.LeafName}'."
                    );
                }

                break;
            case BtNodeKind.Guard:
                if (node.LeafName is null || !leaves.HasCondition(node.LeafName))
                {
                    throw new ArgumentException(
                        $"BT region '{region.Name}' guard references unknown condition '{node.LeafName}'."
                    );
                }

                break;
            case BtNodeKind.Run:
                if (node.LeafName is null || !descriptor.TryGetRegion(node.LeafName, out _))
                {
                    throw new ArgumentException(
                        $"BT region '{region.Name}' Run references unknown region '{node.LeafName}'."
                    );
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

        return region.Kind == RegionKind.Fsm ? new FsmRegionRuntime(this, region) : new BtRegionRuntime(this, region);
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

        public abstract IReadOnlyList<RegionRuntime> ActiveChildren();

        public abstract void Capture(List<string> path, List<BtNodeStatus> nodeStatuses, List<ActiveDelayTimer> delays);
    }
}
