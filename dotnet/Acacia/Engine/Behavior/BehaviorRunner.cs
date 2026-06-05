
#nullable enable

using System;
using System.Collections.Generic;

namespace Acacia.Engine.Behavior;

/// <summary>
/// Executes a <see cref="BehaviorGraphDescriptor"/> against a <see cref="LeafTable"/>. The runner is
/// a pure-managed FSM + behavior-tree interpreter: it owns all runtime state, ticks the root region,
/// and resolves leaf/region references by name.
/// </summary>
/// <remarks>
/// <para>
/// FSM regions reproduce the v1 <c>StateMachineBase</c> semantics exactly: the first tick enters the
/// initial state, later ticks advance per-transition delay timers, evaluate state-specific then
/// any-state transitions in ascending priority (stable tie-break), fire at most one, and otherwise
/// run the active state's update hooks. Behavior-tree regions implement the standard composite,
/// decorator, and leaf semantics with per-instance state persisted across ticks.
/// </para>
/// <para>
/// <b>Stateful leaves.</b> The runner tracks per-leaf activation. While a task/leaf is being ticked
/// it sets <see cref="LeafJustEntered"/> to <see langword="true"/> on the first tick after the leaf
/// becomes active, and <see langword="false"/> on subsequent ticks; a task delegate can query it via
/// <see cref="LeafJustEntered"/>. When a <see cref="LayerStatus.Running"/> leaf or subtree is torn
/// down (reactive guard abort, FSM state exit, parallel cancellation, region exit, reset, or swap)
/// the runner invokes <see cref="OnLeafAbort"/> with the leaf name.
/// </para>
/// </remarks>
public sealed class BehaviorRunner
{
    private BehaviorGraphDescriptor _descriptor;
    private readonly LeafTable _leaves;
    private RegionRuntime _rootRuntime;

    /// <summary>The leaf name currently being ticked (used by <see cref="LeafJustEntered"/>).</summary>
    private string? _activeLeafName;

    /// <summary>Whether the leaf currently being ticked just became active this tick.</summary>
    private bool _activeLeafJustEntered;

    /// <summary>Initializes a new instance of the <see cref="BehaviorRunner"/> class.</summary>
    /// <param name="descriptor">The graph descriptor to execute.</param>
    /// <param name="leaves">The table resolving leaf names to delegates.</param>
    /// <exception cref="ArgumentNullException">An argument is <see langword="null"/>.</exception>
    /// <exception cref="ArgumentException">A referenced leaf, region, body, or Run target is missing or malformed.</exception>
    public BehaviorRunner(BehaviorGraphDescriptor descriptor, LeafTable leaves)
    {
        _descriptor = descriptor ?? throw new ArgumentNullException(nameof(descriptor));
        _leaves = leaves ?? throw new ArgumentNullException(nameof(leaves));
        Validate(descriptor, leaves);
        _rootRuntime = BuildRegionRuntime(descriptor.RootRegion);
    }

    /// <summary>Raised after any FSM region within the graph transitions between states.</summary>
    public event EventHandler<StateChangedEventArgs>? OnStateChanged;

    /// <summary>Invoked when a running leaf or subtree is torn down before completing.</summary>
    public event Action<string>? OnLeafAbort;

    /// <summary>Gets the current state of the root FSM region, or <see langword="null"/> before the first tick / for a BT root.</summary>
    public string? CurrentState => (_rootRuntime as FsmRegionRuntime)?.CurrentState;

    /// <summary>Gets the previous state of the root FSM region, or <see langword="null"/>.</summary>
    public string? PreviousState => (_rootRuntime as FsmRegionRuntime)?.PreviousState;

    /// <summary>Gets the root region's most recently reported status.</summary>
    public LayerStatus Status { get; private set; } = LayerStatus.Running;

    /// <summary>
    /// Gets a value indicating whether the leaf currently being ticked became active this tick.
    /// Only meaningful when queried from within a task delegate registered on the <see cref="LeafTable"/>.
    /// </summary>
    public bool LeafJustEntered => _activeLeafJustEntered;

    /// <summary>Gets the descriptor currently being executed.</summary>
    public BehaviorGraphDescriptor Descriptor => _descriptor;

    /// <summary>Drives the graph by one tick.</summary>
    /// <param name="dt">The elapsed time, in seconds, since the previous tick.</param>
    public void Tick(float dt)
    {
        BehaviorGuards.RequireDeltaTime(dt, nameof(dt));
        Status = _rootRuntime.Tick(dt);
        BehaviorGuards.RequireLayerStatus(Status, nameof(Status));
    }

    /// <summary>Forces the root FSM region to the specified state, bypassing transition conditions.</summary>
    /// <param name="state">The destination state key.</param>
    /// <exception cref="ArgumentException">The root region is not an FSM, or the state is not registered.</exception>
    public void ForceState(string state) => ForceState(_descriptor.RootRegion, state);

    /// <summary>Forces a named FSM region to the specified state, bypassing transition conditions.</summary>
    /// <param name="region">The region to force.</param>
    /// <param name="state">The destination state key.</param>
    /// <exception cref="ArgumentException">The region is unknown, is not an FSM, or the state is not registered.</exception>
    public void ForceState(string region, string state)
    {
        BehaviorGuards.RequireName(region, nameof(region));
        BehaviorGuards.RequireName(state, nameof(state));

        var target = FindFsmRegion(_rootRuntime, region)
            ?? throw new ArgumentException($"No active FSM region named '{region}'.", nameof(region));
        target.ForceState(state);
    }

    /// <summary>Resets the graph to its uninitialized state, aborting any running leaves/subtrees.</summary>
    public void Reset()
    {
        _rootRuntime.Abort();
        _rootRuntime = BuildRegionRuntime(_descriptor.RootRegion);
        Status = LayerStatus.Running;
    }

    /// <summary>
    /// Replaces the executing graph. By default the new graph starts from its initial state; with
    /// <paramref name="preserveState"/>, the root FSM region re-enters a same-named state if present.
    /// </summary>
    /// <param name="descriptor">The replacement descriptor.</param>
    /// <param name="preserveState">Whether to preserve the root FSM region's current state if the new graph defines it.</param>
    /// <returns><see langword="true"/> when the swap succeeds.</returns>
    /// <exception cref="ArgumentException">The replacement graph is invalid for this runner's leaf table.</exception>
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

    /// <summary>Captures a debugging snapshot of the current runtime.</summary>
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

    // ---- Validation -------------------------------------------------------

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
                throw new ArgumentException($"State '{state.Name}' is declared more than once in region '{region.Name}'.");
            }
        }

        if (region.InitialState is null || !stateNames.Contains(region.InitialState))
        {
            throw new ArgumentException($"FSM region '{region.Name}' has missing or unknown initial state '{region.InitialState}'.");
        }

        foreach (var state in region.States)
        {
            ValidateActions(leaves, region, state.OnEnter);
            ValidateActions(leaves, region, state.OnUpdate);
            ValidateActions(leaves, region, state.OnExit);

            if (state.Body is not null && !descriptor.TryGetRegion(state.Body, out _))
            {
                throw new ArgumentException($"State '{state.Name}' in region '{region.Name}' references unknown body region '{state.Body}'.");
            }
        }

        foreach (var transition in region.Transitions)
        {
            if (!transition.IsAnyState && !stateNames.Contains(transition.From))
            {
                throw new ArgumentException($"Transition in region '{region.Name}' has unknown source state '{transition.From}'.");
            }

            if (!stateNames.Contains(transition.To))
            {
                throw new ArgumentException($"Transition in region '{region.Name}' has unknown destination state '{transition.To}'.");
            }

            if (transition.Condition is not null && !leaves.HasCondition(transition.Condition))
            {
                throw new ArgumentException($"Transition in region '{region.Name}' references unknown condition '{transition.Condition}'.");
            }

            if (transition.Guard is not null && !leaves.HasCondition(transition.Guard))
            {
                throw new ArgumentException($"Transition in region '{region.Name}' references unknown guard condition '{transition.Guard}'.");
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

    private static void ValidateBtNode(BehaviorGraphDescriptor descriptor, LeafTable leaves, RegionDescriptor region, BtNode node)
    {
        switch (node.Kind)
        {
            case BtNodeKind.Task:
                if (node.LeafName is null || !leaves.HasTask(node.LeafName))
                {
                    throw new ArgumentException($"BT region '{region.Name}' references unknown task '{node.LeafName}'.");
                }

                break;
            case BtNodeKind.Condition:
                if (node.LeafName is null || !leaves.HasCondition(node.LeafName))
                {
                    throw new ArgumentException($"BT region '{region.Name}' references unknown condition '{node.LeafName}'.");
                }

                break;
            case BtNodeKind.Guard:
                if (node.LeafName is null || !leaves.HasCondition(node.LeafName))
                {
                    throw new ArgumentException($"BT region '{region.Name}' guard references unknown condition '{node.LeafName}'.");
                }

                break;
            case BtNodeKind.Run:
                if (node.LeafName is null || !descriptor.TryGetRegion(node.LeafName, out _))
                {
                    throw new ArgumentException($"BT region '{region.Name}' Run references unknown region '{node.LeafName}'.");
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

    // ---- Runtime construction --------------------------------------------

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

    // ======================================================================
    //  Region runtimes
    // ======================================================================

    private abstract class RegionRuntime
    {
        protected RegionRuntime(BehaviorRunner runner, RegionDescriptor descriptor)
        {
            Runner = runner;
            Descriptor = descriptor;
        }

        protected BehaviorRunner Runner { get; }

        protected RegionDescriptor Descriptor { get; }

        public string RegionName => Descriptor.Name;

        /// <summary>Ticks this region for one frame, returning the status it reports upward.</summary>
        public abstract LayerStatus Tick(float dt);

        /// <summary>Tears down any running leaves/subtrees (invoking abort callbacks).</summary>
        public abstract void Abort();

        /// <summary>Contributes to a debugging snapshot.</summary>
        public abstract void Capture(List<string> path, List<BtNodeStatus> nodeStatuses, List<ActiveDelayTimer> delays);
    }

    // ----------------------------------------------------------------------
    //  FSM region
    // ----------------------------------------------------------------------

    private sealed class FsmRegionRuntime : RegionRuntime
    {
        /// <summary>A transition plus its delay timer and stable declaration index.</summary>
        private sealed class TransitionState
        {
            public TransitionState(TransitionDescriptor descriptor, int declarationIndex)
            {
                Descriptor = descriptor;
                DeclarationIndex = declarationIndex;
            }

            public TransitionDescriptor Descriptor { get; }

            public int DeclarationIndex { get; }

            public float Timer { get; set; }
        }

        private readonly Dictionary<string, StateDescriptor> _states = new(StringComparer.Ordinal);
        private readonly List<TransitionState> _allTransitions = new();
        private readonly Dictionary<string, List<TransitionState>> _transitionsByState = new(StringComparer.Ordinal);
        private readonly List<TransitionState> _anyStateTransitions = new();

        private string? _currentState;
        private string? _previousState;
        private RegionRuntime? _bodyRuntime;
        private LayerStatus _bodyStatus = LayerStatus.Running;

        public FsmRegionRuntime(BehaviorRunner runner, RegionDescriptor descriptor)
            : base(runner, descriptor)
        {
            foreach (var state in descriptor.States)
            {
                _states[state.Name] = state;
            }

            var index = 0;
            foreach (var transition in descriptor.Transitions)
            {
                var state = new TransitionState(transition, index++);
                _allTransitions.Add(state);

                if (transition.IsAnyState)
                {
                    _anyStateTransitions.Add(state);
                }
                else
                {
                    if (!_transitionsByState.TryGetValue(transition.From, out var list))
                    {
                        list = new List<TransitionState>();
                        _transitionsByState[transition.From] = list;
                    }

                    list.Add(state);
                }
            }

            // Sort each bucket by priority (ascending), ties broken by declaration order. Performed
            // once at construction so per-tick evaluation iterates in the correct, stable order.
            foreach (var bucket in _transitionsByState.Values)
            {
                SortStable(bucket);
            }

            SortStable(_anyStateTransitions);
        }

        public string? CurrentState => _currentState;

        public string? PreviousState => _previousState;

        public RegionRuntime? ActiveBodyRuntime => _bodyRuntime;

        public bool HasState(string state) => _states.ContainsKey(state);

        public override LayerStatus Tick(float dt)
        {
            if (_currentState is null)
            {
                EnterInitialState();
                return CurrentReportedStatus();
            }

            // Advance all transition delay timers (v1 accumulates the current state's bucket and the
            // any-state bucket; we advance all and rely on reset-on-entry, which is equivalent).
            for (var i = 0; i < _allTransitions.Count; i++)
            {
                _allTransitions[i].Timer += dt;
            }

            // Tick the active body sub-region (if any) before evaluating body-completion transitions.
            if (_bodyRuntime is not null)
            {
                _bodyStatus = _bodyRuntime.Tick(dt);
            }

            if (TryTransition())
            {
                return CurrentReportedStatus();
            }

            // No transition fired; run the update hooks for the current state.
            if (_states.TryGetValue(_currentState, out var definition))
            {
                InvokeActions(definition.OnUpdate);
            }

            return CurrentReportedStatus();
        }

        private LayerStatus CurrentReportedStatus()
        {
            if (_currentState is not null
                && _states.TryGetValue(_currentState, out var def)
                && def.Terminal is { } terminal)
            {
                return terminal;
            }

            return LayerStatus.Running;
        }

        private bool TryTransition()
        {
            var stateBucket = _transitionsByState.TryGetValue(_currentState!, out var list)
                ? list
                : null;

            if (stateBucket is not null)
            {
                var fired = EvaluateBucket(stateBucket, skipSelfTarget: false);
                if (fired is not null)
                {
                    ChangeState(fired.Descriptor.To, fired.Descriptor.Priority, forced: false);
                    return true;
                }
            }

            var anyFired = EvaluateBucket(_anyStateTransitions, skipSelfTarget: true);
            if (anyFired is not null)
            {
                ChangeState(anyFired.Descriptor.To, anyFired.Descriptor.Priority, forced: false);
                return true;
            }

            return false;
        }

        private TransitionState? EvaluateBucket(List<TransitionState> bucket, bool skipSelfTarget)
        {
            for (var i = 0; i < bucket.Count; i++)
            {
                var entry = bucket[i];
                var transition = entry.Descriptor;

                // Any-state transitions never target the current state (prevents re-entry loops).
                if (skipSelfTarget && string.Equals(transition.To, _currentState, StringComparison.Ordinal))
                {
                    continue;
                }

                if (transition.OnStatus is { } onStatus)
                {
                    // Body-completion transition: fires when the active body reports this status.
                    if (_bodyRuntime is not null && _bodyStatus == onStatus)
                    {
                        return entry;
                    }

                    continue;
                }

                if (TryEvaluate(entry))
                {
                    return entry;
                }
            }

            return null;
        }

        /// <summary>
        /// Mirrors the v1 <c>TryEvaluate</c>: returns true if the transition should fire now and
        /// mutates the delay timer on cancel/wait outcomes (false condition resets to zero).
        /// </summary>
        private bool TryEvaluate(TransitionState entry)
        {
            var transition = entry.Descriptor;

            if (transition.Condition is not null
                && !Runner.RequireCondition(transition.Condition)())
            {
                entry.Timer = 0f;
                return false;
            }

            if (transition.Delay <= 0f)
            {
                return true;
            }

            if (entry.Timer < transition.Delay)
            {
                return false;
            }

            if (transition.Guard is not null
                && !Runner.RequireCondition(transition.Guard)())
            {
                entry.Timer = 0f;
                return false;
            }

            return true;
        }

        public void ForceState(string state)
        {
            BehaviorGuards.RequireName(state, nameof(state));
            if (!_states.ContainsKey(state))
            {
                throw new ArgumentException($"State '{state}' is not registered in region '{RegionName}'.", nameof(state));
            }

            ChangeState(state, 0, forced: true);
        }

        private void ChangeState(string toState, int priority, bool forced)
        {
            var fromState = _currentState;

            if (fromState is not null && _states.TryGetValue(fromState, out var fromDefinition))
            {
                TearDownBody();
                InvokeActions(fromDefinition.OnExit);
            }

            _previousState = fromState;
            _currentState = toState;
            ResetAllTimers();

            if (_states.TryGetValue(toState, out var toDefinition))
            {
                EnterBody(toDefinition);
                InvokeActions(toDefinition.OnEnter);
            }

            Runner.RaiseStateChanged(RegionName, fromState, toState, priority, forced);
        }

        private void EnterInitialState()
        {
            var initial = Descriptor.InitialState!;
            _currentState = initial;
            ResetAllTimers();

            if (_states.TryGetValue(initial, out var definition))
            {
                EnterBody(definition);
                InvokeActions(definition.OnEnter);
            }

            Runner.RaiseStateChanged(RegionName, null, initial, 0, false);
        }

        private void EnterBody(StateDescriptor state)
        {
            _bodyStatus = LayerStatus.Running;
            _bodyRuntime = state.Body is null ? null : Runner.BuildRegionRuntime(state.Body);
        }

        private void TearDownBody()
        {
            _bodyRuntime?.Abort();
            _bodyRuntime = null;
            _bodyStatus = LayerStatus.Running;
        }

        private void ResetAllTimers()
        {
            for (var i = 0; i < _allTransitions.Count; i++)
            {
                _allTransitions[i].Timer = 0f;
            }
        }

        private void InvokeActions(IReadOnlyList<string> actions)
        {
            for (var i = 0; i < actions.Count; i++)
            {
                Runner.RequireAction(actions[i])();
            }
        }

        public override void Abort() => TearDownBody();

        public override void Capture(List<string> path, List<BtNodeStatus> nodeStatuses, List<ActiveDelayTimer> delays)
        {
            if (_currentState is not null)
            {
                path.Add($"{RegionName}:{_currentState}");

                for (var i = 0; i < _allTransitions.Count; i++)
                {
                    var entry = _allTransitions[i];
                    if (entry.Descriptor.Delay > 0f && entry.Timer > 0f)
                    {
                        delays.Add(new ActiveDelayTimer(
                            RegionName, entry.Descriptor.From, entry.Descriptor.To, entry.Timer, entry.Descriptor.Delay));
                    }
                }
            }

            _bodyRuntime?.Capture(path, nodeStatuses, delays);
        }

        private static void SortStable(List<TransitionState> list)
        {
            list.Sort(static (a, b) =>
            {
                var byPriority = a.Descriptor.Priority.CompareTo(b.Descriptor.Priority);
                return byPriority != 0 ? byPriority : a.DeclarationIndex.CompareTo(b.DeclarationIndex);
            });
        }
    }

    // ----------------------------------------------------------------------
    //  Behavior-tree region
    // ----------------------------------------------------------------------

    private sealed class BtRegionRuntime : RegionRuntime
    {
        private readonly BtNodeRuntime _root;

        public BtRegionRuntime(BehaviorRunner runner, RegionDescriptor descriptor)
            : base(runner, descriptor)
        {
            _root = BtNodeRuntime.Create(runner, descriptor.Root!, "0");
        }

        public override LayerStatus Tick(float dt) => _root.Tick(dt);

        public override void Abort() => _root.Abort();

        public override void Capture(List<string> path, List<BtNodeStatus> nodeStatuses, List<ActiveDelayTimer> delays)
        {
            path.Add($"{RegionName}:bt");
            _root.Capture(nodeStatuses);
        }
    }

    // ======================================================================
    //  Behavior-tree node runtimes
    // ======================================================================

    private abstract class BtNodeRuntime
    {
        protected BtNodeRuntime(BehaviorRunner runner, BtNode node, string path)
        {
            Runner = runner;
            Node = node;
            Path = path;
        }

        protected BehaviorRunner Runner { get; }

        protected BtNode Node { get; }

        protected string Path { get; }

        /// <summary>The status reported on the most recent tick; used for snapshots.</summary>
        public LayerStatus LastStatus { get; protected set; } = LayerStatus.Running;

        /// <summary>Whether this node is currently mid-execution (Running and ticked at least once).</summary>
        protected bool IsActive { get; set; }

        public abstract LayerStatus Tick(float dt);

        /// <summary>Tears this node (and descendants) down, invoking abort callbacks for running leaves.</summary>
        public abstract void Abort();

        /// <summary>Returns true when this node's reactive guard wants to abort lower-priority siblings.</summary>
        public virtual bool ShouldAbortLowerPriority() => false;

        public virtual void Capture(List<BtNodeStatus> nodeStatuses)
        {
            nodeStatuses.Add(new BtNodeStatus(Path, Node.Kind, LastStatus));
        }

        public static BtNodeRuntime Create(BehaviorRunner runner, BtNode node, string path)
        {
            return node.Kind switch
            {
                BtNodeKind.Sequence => new SequenceRuntime(runner, node, path),
                BtNodeKind.Selector => new SelectorRuntime(runner, node, path),
                BtNodeKind.Parallel => new ParallelRuntime(runner, node, path),
                BtNodeKind.Invert => new InvertRuntime(runner, node, path),
                BtNodeKind.Repeat => new RepeatRuntime(runner, node, path),
                BtNodeKind.Cooldown => new CooldownRuntime(runner, node, path),
                BtNodeKind.Timeout => new TimeoutRuntime(runner, node, path),
                BtNodeKind.Guard => new GuardRuntime(runner, node, path),
                BtNodeKind.Wait => new WaitRuntime(runner, node, path),
                BtNodeKind.Task => new TaskRuntime(runner, node, path),
                BtNodeKind.Condition => new ConditionRuntime(runner, node, path),
                BtNodeKind.Run => new RunRuntime(runner, node, path),
                _ => throw new ArgumentOutOfRangeException(nameof(node), node.Kind, "Unknown BT node kind."),
            };
        }

        protected static BtNodeRuntime[] CreateChildren(BehaviorRunner runner, BtNode node, string path)
        {
            var children = new BtNodeRuntime[node.Children.Count];
            for (var i = 0; i < node.Children.Count; i++)
            {
                children[i] = Create(runner, node.Children[i], $"{path}/{i}");
            }

            return children;
        }
    }

    private abstract class CompositeRuntime : BtNodeRuntime
    {
        protected readonly BtNodeRuntime[] Children;

        protected CompositeRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
            Children = CreateChildren(runner, node, path);
        }

        public override void Capture(List<BtNodeStatus> nodeStatuses)
        {
            base.Capture(nodeStatuses);
            foreach (var child in Children)
            {
                child.Capture(nodeStatuses);
            }
        }

        public override void Abort()
        {
            for (var i = 0; i < Children.Length; i++)
            {
                Children[i].Abort();
            }

            IsActive = false;
        }

        public override bool ShouldAbortLowerPriority()
        {
            for (var i = 0; i < Children.Length; i++)
            {
                if (Children[i].ShouldAbortLowerPriority())
                {
                    return true;
                }
            }

            return false;
        }
    }

    private sealed class SequenceRuntime : CompositeRuntime
    {
        private int _current;

        public SequenceRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _current = 0;
                IsActive = true;
            }

            while (_current < Children.Length)
            {
                var status = Children[_current].Tick(dt);
                if (status == LayerStatus.Running)
                {
                    return LastStatus = LayerStatus.Running;
                }

                if (status == LayerStatus.Failure)
                {
                    IsActive = false;
                    return LastStatus = LayerStatus.Failure;
                }

                _current++;
            }

            IsActive = false;
            return LastStatus = LayerStatus.Success;
        }
    }

    private sealed class SelectorRuntime : CompositeRuntime
    {
        private int _current;

        public SelectorRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _current = 0;
                IsActive = true;
            }

            if (_current > 0)
            {
                for (var i = 0; i < _current; i++)
                {
                    if (Children[i].ShouldAbortLowerPriority())
                    {
                        Children[_current].Abort();
                        _current = i;
                        break;
                    }
                }
            }

            while (_current < Children.Length)
            {
                var status = Children[_current].Tick(dt);
                if (status == LayerStatus.Running)
                {
                    return LastStatus = LayerStatus.Running;
                }

                if (status == LayerStatus.Success)
                {
                    IsActive = false;
                    return LastStatus = LayerStatus.Success;
                }

                _current++;
            }

            IsActive = false;
            return LastStatus = LayerStatus.Failure;
        }
    }

    private sealed class ParallelRuntime : CompositeRuntime
    {
        private readonly bool[] _done;
        private readonly LayerStatus[] _results;

        public ParallelRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
            _done = new bool[Children.Length];
            _results = new LayerStatus[Children.Length];
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                Array.Clear(_done, 0, _done.Length);
                IsActive = true;
            }

            var successes = 0;
            var failures = 0;

            for (var i = 0; i < Children.Length; i++)
            {
                if (!_done[i])
                {
                    var status = Children[i].Tick(dt);
                    if (status != LayerStatus.Running)
                    {
                        _done[i] = true;
                        _results[i] = status;
                    }
                }

                if (_done[i])
                {
                    if (_results[i] == LayerStatus.Success)
                    {
                        successes++;
                    }
                    else
                    {
                        failures++;
                    }
                }
            }

            LayerStatus? resolved = Node.ParallelPolicy switch
            {
                ParallelPolicy.RequireOne when successes > 0 => LayerStatus.Success,
                ParallelPolicy.RequireOne when failures == Children.Length => LayerStatus.Failure,
                ParallelPolicy.RequireAll when failures > 0 => LayerStatus.Failure,
                ParallelPolicy.RequireAll when successes == Children.Length => LayerStatus.Success,
                _ => null,
            };

            if (resolved is { } outcome)
            {
                // Abort any children still running when the parallel resolves.
                for (var i = 0; i < Children.Length; i++)
                {
                    if (!_done[i])
                    {
                        Children[i].Abort();
                    }
                }

                IsActive = false;
                return LastStatus = outcome;
            }

            return LastStatus = LayerStatus.Running;
        }
    }

    private abstract class DecoratorRuntime : BtNodeRuntime
    {
        protected readonly BtNodeRuntime Child;

        protected DecoratorRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
            Child = Create(runner, node.Children[0], $"{path}/0");
        }

        public override void Capture(List<BtNodeStatus> nodeStatuses)
        {
            base.Capture(nodeStatuses);
            Child.Capture(nodeStatuses);
        }

        public override void Abort()
        {
            Child.Abort();
            IsActive = false;
        }

        public override bool ShouldAbortLowerPriority() => Child.ShouldAbortLowerPriority();
    }

    private sealed class InvertRuntime : DecoratorRuntime
    {
        public InvertRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            var status = Child.Tick(dt);
            return LastStatus = status switch
            {
                LayerStatus.Success => LayerStatus.Failure,
                LayerStatus.Failure => LayerStatus.Success,
                _ => LayerStatus.Running,
            };
        }
    }

    private sealed class RepeatRuntime : DecoratorRuntime
    {
        private int _completed;

        public RepeatRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _completed = 0;
                IsActive = true;
            }

            var status = Child.Tick(dt);
            if (status == LayerStatus.Running)
            {
                return LastStatus = LayerStatus.Running;
            }

            _completed++;

            if (Node.RepeatCount >= 0 && _completed >= Node.RepeatCount)
            {
                IsActive = false;
                return LastStatus = LayerStatus.Success;
            }

            // Forever (-1) or not yet reached count: report Running and re-run the child next tick.
            return LastStatus = LayerStatus.Running;
        }
    }

    private sealed class CooldownRuntime : DecoratorRuntime
    {
        private float _sinceCompletion;
        private bool _primed;

        public CooldownRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (_primed)
            {
                _sinceCompletion += dt;
                if (_sinceCompletion < Node.Seconds)
                {
                    return LastStatus = LayerStatus.Failure;
                }
            }

            var status = Child.Tick(dt);
            if (status != LayerStatus.Running)
            {
                _primed = true;
                _sinceCompletion = 0f;
            }

            return LastStatus = status;
        }

        public override void Abort()
        {
            base.Abort();
            _primed = false;
            _sinceCompletion = 0f;
        }
    }

    private sealed class TimeoutRuntime : DecoratorRuntime
    {
        private float _elapsed;

        public TimeoutRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _elapsed = 0f;
                IsActive = true;
            }

            _elapsed += dt;
            if (_elapsed > Node.Seconds)
            {
                Child.Abort();
                IsActive = false;
                return LastStatus = LayerStatus.Failure;
            }

            var status = Child.Tick(dt);
            if (status != LayerStatus.Running)
            {
                IsActive = false;
            }

            return LastStatus = status;
        }
    }

    private sealed class GuardRuntime : DecoratorRuntime
    {
        public GuardRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            var passes = Runner.RequireCondition(Node.LeafName!)();
            if (!passes)
            {
                // Reactive abort: if the child is mid-run, tear it down per the abort policy.
                if (Node.AbortPolicy is AbortPolicy.Self or AbortPolicy.Both)
                {
                    Child.Abort();
                }

                return LastStatus = LayerStatus.Failure;
            }

            return LastStatus = Child.Tick(dt);
        }

        public override bool ShouldAbortLowerPriority() =>
            Node.AbortPolicy is AbortPolicy.LowerPriority or AbortPolicy.Both
            && Runner.RequireCondition(Node.LeafName!)();
    }

    private sealed class WaitRuntime : BtNodeRuntime
    {
        private float _elapsed;

        public WaitRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _elapsed = 0f;
                IsActive = true;
            }

            _elapsed += dt;
            if (_elapsed >= Node.Seconds)
            {
                IsActive = false;
                return LastStatus = LayerStatus.Success;
            }

            return LastStatus = LayerStatus.Running;
        }

        public override void Abort()
        {
            IsActive = false;
            _elapsed = 0f;
        }
    }

    private sealed class TaskRuntime : BtNodeRuntime
    {
        public TaskRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            var justEntered = !IsActive;
            IsActive = true;

            var task = Runner.RequireTask(Node.LeafName!);

            // Expose LeafJustEntered/active-leaf identity for the duration of the task call.
            var prevName = Runner._activeLeafName;
            var prevEntered = Runner._activeLeafJustEntered;
            Runner._activeLeafName = Node.LeafName;
            Runner._activeLeafJustEntered = justEntered;
            try
            {
                var status = task();
                BehaviorGuards.RequireLayerStatus(status, Node.LeafName!);
                if (status != LayerStatus.Running)
                {
                    IsActive = false;
                }

                return LastStatus = status;
            }
            finally
            {
                Runner._activeLeafName = prevName;
                Runner._activeLeafJustEntered = prevEntered;
            }
        }

        public override void Abort()
        {
            if (IsActive)
            {
                IsActive = false;
                if (Node.LeafName is not null)
                {
                    Runner.RaiseLeafAbort(Node.LeafName);
                }
            }
        }
    }

    private sealed class ConditionRuntime : BtNodeRuntime
    {
        public ConditionRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            var value = Runner.RequireCondition(Node.LeafName!)();
            return LastStatus = value ? LayerStatus.Success : LayerStatus.Failure;
        }

        public override void Abort() => IsActive = false;
    }

    private sealed class RunRuntime : BtNodeRuntime
    {
        private RegionRuntime? _region;

        public RunRuntime(BehaviorRunner runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _region = Runner.BuildRegionRuntime(Node.LeafName!);
                IsActive = true;
            }

            var status = _region!.Tick(dt);
            if (status != LayerStatus.Running)
            {
                _region.Abort();
                _region = null;
                IsActive = false;
            }

            return LastStatus = status;
        }

        public override void Abort()
        {
            if (IsActive)
            {
                _region?.Abort();
                _region = null;
                IsActive = false;
            }
        }
    }

    private Func<bool> RequireCondition(string name)
    {
        if (_leaves.TryGetCondition(name, out var condition))
            return condition;
        throw new InvalidOperationException($"Behavior graph references missing condition '{name}'.");
    }

    private Func<LayerStatus> RequireTask(string name)
    {
        if (_leaves.TryGetTask(name, out var task))
            return task;
        throw new InvalidOperationException($"Behavior graph references missing task '{name}'.");
    }

    private Action RequireAction(string name)
    {
        if (_leaves.TryGetAction(name, out var action))
            return action;
        throw new InvalidOperationException($"Behavior graph references missing action '{name}'.");
    }
}
