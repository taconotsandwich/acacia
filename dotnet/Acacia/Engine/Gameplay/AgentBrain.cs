
#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Gameplay;

/// <summary>
/// An ECS-resident, self-ticking behavior brain. Attach a concrete subclass that declares its leaves
/// with <c>[Condition]</c>/<c>[Task]</c>/<c>[Action]</c> (the source generator binds them), assign a
/// <see cref="BehaviorGraphAsset"/>, and the engine drives the graph from the clock the brain owns,
/// every frame by default.
/// </summary>
/// <remarks>
/// <para>
/// On its first tick (or via <see cref="EnsureInitialized"/>) the brain loads its assigned asset,
/// binds this instance's leaves into a fresh <see cref="LeafTable"/> through the generated
/// <see cref="ILeafProvider"/>, validates the asset's <see cref="BehaviorGraphAsset.RequiredLeaves"/>
/// against the bound table, and constructs a <see cref="BehaviorRunner"/>.
/// </para>
/// <para>
/// <b>Deferred graph swaps.</b> <see cref="SetGraph"/> validates the candidate graph immediately and
/// returns whether it is compatible, but defers the actual swap to the next tick of the brain's
/// clock. This makes it safe to request a swap from inside a leaf: the running graph is never mutated
/// mid-tick.
/// </para>
/// <para>
/// <b>Clocks.</b> Exactly one source advances a brain: the frame update, the fixed update, or a script
/// calling <see cref="Tick"/>. Any other attempt is refused and counted in <see cref="RejectedTicks"/>,
/// so a graph cannot advance twice in one step. A tick interval above 1 evaluates less often than the
/// clock runs, on a phase that is stable per instance, and <see cref="DeltaTime"/> covers the skipped time.
/// </para>
/// <para>
/// <b>Feedback.</b> Other systems report results with <see cref="PostFeedback"/>, naming the activation
/// from <see cref="LeafExecution"/>. Outcomes reach <see cref="OnFeedback"/> at the start of a later
/// evaluation, in order, so a report can never re-enter the running graph.
/// </para>
/// <para>
/// <b>Lifecycle.</b> Disabling the brain stops its execution, because a disabled brain no longer
/// ticks; enabling it again starts a new execution. Destroying the brain releases the execution.
/// </para>
/// <para>
/// <b>Blackboard vs ECS.</b> Leaves may read and write ECS components on the owning node through the
/// inherited <c>Get&lt;T&gt;()</c>/<c>Require&lt;T&gt;()</c>/<c>TryGet&lt;T&gt;()</c> accessors, or use
/// <see cref="Scratch"/> for graph-private working memory.
/// </para>
/// </remarks>
public abstract class AgentBrain : AcaciaScript, IUpdate, IFixedUpdate, IOnEnable, IOnDisable, IOnDestroy
{
    [SerializeField]
    protected AssetRef<BehaviorGraphAsset> _graph;

    [SerializeField]
    protected BehaviorClock _clock = BehaviorClock.Frame;

    [SerializeField]
    protected uint _tickInterval = 1;

    [SerializeField]
    protected PausePolicy _pausePolicy = PausePolicy.Freeze;

    private BehaviorRunner? _runner;
    private BehaviorGraphAsset? _activeAsset;
    private bool _initialized;
    private bool _stoppedByDisable;

    // A swap requested via SetGraph, applied at the next tick of the brain's clock.
    private PendingSwap? _pendingSwap;

    /// <summary>Raised after any FSM region within this brain's graph transitions between states.</summary>
    public event EventHandler<Behavior.StateChangedEventArgs>? OnStateChanged;

    /// <summary>Raised after the brain's graph is replaced via a successful <see cref="SetGraph"/>.</summary>
    public event EventHandler<GraphChangedEventArgs>? OnGraphChanged;

    /// <summary>Raised once for every task that started, when that activation ends (forwarded from the runner).</summary>
    public event EventHandler<TaskExitEventArgs>? OnTaskExit;

    /// <summary>Raised for each posted outcome at the start of the evaluation that receives it (forwarded from the runner).</summary>
    public event EventHandler<FeedbackEventArgs>? OnFeedback;

    /// <summary>Gets or sets the assigned graph asset reference. Assigning routes through <see cref="SetGraph"/>.</summary>
    /// <remarks>
    /// Before the brain is initialized, the setter simply records the reference. After initialization,
    /// the setter performs a (deferred) swap with <c>preserveState: false</c>; use <see cref="SetGraph"/>
    /// directly when you need to preserve state or observe the success result.
    /// </remarks>
    public AssetRef<BehaviorGraphAsset> Graph
    {
        get => _graph;
        set
        {
            if (!_initialized)
            {
                _graph = value;
                return;
            }

            SetGraph(value);
        }
    }

    /// <summary>Gets the asset currently driving the brain, or <see langword="null"/> before initialization.</summary>
    public BehaviorGraphAsset? ActiveAsset => _activeAsset;

    /// <summary>Gets the current state of the root FSM region, or <see langword="null"/> before the first tick / for a BT root.</summary>
    public string? CurrentState => _runner?.CurrentState;

    /// <summary>Gets the previous state of the root FSM region, or <see langword="null"/>.</summary>
    public string? PreviousState => _runner?.PreviousState;

    /// <summary>Gets the root region's most recently reported status, or <see cref="LayerStatus.Running"/> before the first tick.</summary>
    public LayerStatus Status => _runner?.Status ?? LayerStatus.Running;

    /// <summary>Gets whether the execution can still advance, or <see cref="ExecutionPhase.Active"/> before initialization.</summary>
    public ExecutionPhase Phase => _runner?.Phase ?? ExecutionPhase.Active;

    /// <summary>Gets whether ticks are frozen by <see cref="Pause"/>.</summary>
    public bool IsPaused => _runner?.IsPaused ?? false;

    /// <summary>Gets the clock that owns this brain's execution.</summary>
    public BehaviorClock Clock => _clock;

    /// <summary>Gets how many steps of an automatic clock make one evaluation.</summary>
    public uint TickInterval => _tickInterval;

    /// <summary>Gets this instance's stable offset within <see cref="TickInterval"/>, or zero before initialization.</summary>
    public uint TickPhase => _runner?.TickPhase ?? 0;

    /// <summary>Gets what happens to the time that passes while this brain is paused.</summary>
    public PausePolicy PausePolicy => _pausePolicy;

    /// <summary>Gets how many ticks were refused because another source owns the clock or the step already advanced.</summary>
    public uint RejectedTicks => _runner?.RejectedTicks ?? 0;

    /// <summary>Gets how many accepted outcomes were dropped because their activation ended before delivery.</summary>
    public uint DroppedFeedback => _runner?.DroppedFeedback ?? 0;

    /// <summary>
    /// Gets a value indicating whether the leaf currently being ticked became active this tick. Only
    /// meaningful when queried from within one of this brain's task leaves.
    /// </summary>
    protected bool LeafJustEntered => _runner?.LeafJustEntered ?? false;

    /// <summary>
    /// Gets the identity of the activation the leaf currently being invoked runs for. Only meaningful
    /// when queried from within one of this brain's leaves.
    /// </summary>
    protected ulong LeafExecution => _runner?.LeafExecution ?? 0;

    /// <summary>
    /// Gets the time, in seconds, the evaluation running the current leaf covers, including steps a lower
    /// tick rate skipped (convenience for leaves).
    /// </summary>
    protected float DeltaTime => _runner?.LeafDeltaTime ?? Time.DeltaTime;

    /// <summary>Gets the per-brain blackboard for graph-private working memory.</summary>
    protected Blackboard Scratch { get; } = new();

    /// <summary>Advances a frame-driven brain.</summary>
    void IUpdate.Update() => Advance(BehaviorClock.Frame, Time.FrameCount, Time.DeltaTime);

    /// <summary>Advances a fixed-driven brain.</summary>
    void IFixedUpdate.FixedUpdate() => Advance(BehaviorClock.Fixed, Time.FixedTickCount, Time.FixedDeltaTime);

    /// <summary>Advances a manually driven brain by one evaluation, after applying any pending deferred graph swap.</summary>
    /// <exception cref="InvalidOperationException">
    /// The brain has no graph, or another clock owns it. The refusal is also counted in <see cref="RejectedTicks"/>.
    /// </exception>
    public void Tick(float dt)
    {
        EnsureInitialized();
        if (_clock == BehaviorClock.Manual)
        {
            ApplyPendingSwap();
        }

        RequireRunner().Tick(dt);
    }

    /// <summary>
    /// Assigns the clock that owns this brain's execution. The configuration survives restarts and
    /// graph replacement.
    /// </summary>
    /// <param name="clock">The only source allowed to advance the brain.</param>
    /// <param name="tickInterval">How many steps make one evaluation. A manual clock always evaluates, so it must be 1.</param>
    /// <param name="pausePolicy">What happens to the time that passes while paused.</param>
    public void ConfigureClock(
        BehaviorClock clock,
        uint tickInterval = 1,
        PausePolicy pausePolicy = PausePolicy.Freeze)
    {
        BehaviorGuards.RequireClock(clock, tickInterval, pausePolicy);
        _clock = clock;
        _tickInterval = tickInterval;
        _pausePolicy = pausePolicy;
        _runner?.ConfigureClock(clock, tickInterval, pausePolicy);
    }

    /// <summary>
    /// Queues an outcome for an activation, to be delivered through <see cref="OnFeedback"/> at the start
    /// of a later evaluation. Posting never runs the graph.
    /// </summary>
    /// <param name="execution">The activation, as <see cref="LeafExecution"/> reported it.</param>
    /// <param name="kind">The sender's outcome kind.</param>
    /// <param name="value">The sender's outcome value.</param>
    public FeedbackResult PostFeedback(ulong execution, uint kind, ulong value) =>
        _runner?.PostFeedback(execution, kind, value) ?? FeedbackResult.StaleExecution;

    /// <summary>Starts a new execution when this brain's own disable stopped the previous one.</summary>
    void IOnEnable.OnEnable()
    {
        if (_stoppedByDisable)
        {
            _stoppedByDisable = false;
            _runner?.Reset();
        }
    }

    /// <summary>Stops the execution, because a disabled brain no longer ticks it.</summary>
    void IOnDisable.OnDisable()
    {
        if (_runner is { } runner &&
            runner.TryGetPhase(out ExecutionPhase phase) &&
            phase == ExecutionPhase.Active)
        {
            _stoppedByDisable = true;
            runner.StopIfOwnerLive(ExitCause.Disabled);
        }
    }

    /// <summary>Releases the execution. The native owner cleanup does not depend on this callback.</summary>
    void IOnDestroy.OnDestroy()
    {
        BehaviorRunner? runner = _runner;
        _runner = null;
        _activeAsset = null;
        _pendingSwap = null;
        runner?.Dispose();
    }

    /// <summary>
    /// Forces the root FSM region to the specified state, bypassing transition conditions.
    /// </summary>
    /// <param name="state">The destination state key.</param>
    /// <exception cref="InvalidOperationException">The brain has no graph.</exception>
    /// <exception cref="ArgumentException">The root region is not an FSM, or the state is not registered.</exception>
    public void ForceState(string state)
    {
        EnsureInitialized();
        RequireRunner().ForceState(state);
    }

    /// <summary>Forces a named FSM region to the specified state, bypassing transition conditions.</summary>
    /// <param name="region">The region to force.</param>
    /// <param name="state">The destination state key.</param>
    /// <exception cref="InvalidOperationException">The brain has no graph.</exception>
    /// <exception cref="ArgumentException">The region is unknown, is not an FSM, or the state is not registered.</exception>
    public void ForceState(string region, string state)
    {
        EnsureInitialized();
        RequireRunner().ForceState(region, state);
    }

    /// <summary>
    /// Restarts the graph from its initial state with new execution identities, ending any running
    /// leaves/subtrees. A disabled brain restarts when it is enabled again.
    /// </summary>
    /// <exception cref="InvalidOperationException">The brain has no graph.</exception>
    public void Reset()
    {
        EnsureInitialized();
        BehaviorRunner runner = RequireRunner();
        if (!_stoppedByDisable)
        {
            runner.Reset();
        }
    }

    /// <summary>Freezes the execution; every activation stays alive until <see cref="Resume"/>.</summary>
    /// <exception cref="InvalidOperationException">The brain has no graph.</exception>
    public void Pause()
    {
        EnsureInitialized();
        RequireRunner().Pause();
    }

    /// <summary>Continues the same execution after <see cref="Pause"/>.</summary>
    /// <exception cref="InvalidOperationException">The brain has no graph.</exception>
    public void Resume()
    {
        EnsureInitialized();
        RequireRunner().Resume();
    }

    /// <summary>Ends every activation and stops the execution until <see cref="Reset"/> or a graph replacement.</summary>
    /// <exception cref="InvalidOperationException">The brain has no graph.</exception>
    public void Stop()
    {
        EnsureInitialized();
        _stoppedByDisable = false;
        RequireRunner().Stop();
    }

    /// <summary>Captures a debugging snapshot of the current runtime.</summary>
    /// <exception cref="InvalidOperationException">The brain has no graph.</exception>
    public BehaviorSnapshot CaptureSnapshot()
    {
        EnsureInitialized();
        return RequireRunner().CaptureSnapshot();
    }

    /// <summary>
    /// Requests a replacement graph. The candidate is validated immediately (loaded, its leaves bound,
    /// and its <see cref="BehaviorGraphAsset.RequiredLeaves"/> checked against this brain); the actual
    /// swap is deferred to the next tick of the brain's clock, so this is safe to call from inside a leaf.
    /// </summary>
    /// <param name="graph">The replacement graph asset reference.</param>
    /// <param name="preserveState">Whether to re-enter a same-named root FSM state in the new graph.</param>
    /// <returns>
    /// <see langword="true"/> if the candidate is compatible and a swap has been scheduled or applied.
    /// </returns>
    /// <exception cref="InvalidOperationException">The graph cannot be loaded or has no descriptor.</exception>
    /// <exception cref="BehaviorContractException">The graph references leaves this brain does not define.</exception>
    public bool SetGraph(AssetRef<BehaviorGraphAsset> graph, bool preserveState = false)
    {
        // Validate eagerly so we can report success synchronously while deferring the swap itself.
        BehaviorGraphAsset asset = LoadAsset(graph);
        LeafTable table = BuildLeafTable();
        ValidateContract(asset, table);

        if (asset.Descriptor is null)
        {
            throw new InvalidOperationException($"AgentBrain.SetGraph rejected graph '{graph}': the asset has no descriptor.");
        }

        if (!_initialized || _runner is null)
        {
            // Not yet running: adopt the graph directly so the first tick uses it.
            _graph = graph;
            AdoptGraph(asset, table, raiseEvent: false);
            _initialized = true;
            return true;
        }

        // Running: defer the prepared swap to the next tick so leaves can request it safely.
        _pendingSwap = new PendingSwap(graph, asset, table, preserveState);
        return true;
    }

    /// <summary>
    /// Ensures the brain has loaded its asset, bound its leaves, validated the contract, and built its
    /// runner. Invoked automatically on the first tick; call it explicitly to surface configuration
    /// errors eagerly (for example from a Start hook).
    /// </summary>
    /// <exception cref="InvalidOperationException">No graph is assigned, or the asset failed to load.</exception>
    /// <exception cref="BehaviorContractException">The asset references leaves this brain does not define.</exception>
    public void EnsureInitialized()
    {
        if (_initialized)
        {
            return;
        }

        if (_graph.IsEmpty)
        {
            throw new InvalidOperationException(
                $"AgentBrain '{GetType().Name}' has no behavior graph assigned.");
        }

        var asset = LoadAsset(_graph);
        if (asset.Descriptor is null)
        {
            throw new InvalidOperationException(
                $"AgentBrain '{GetType().Name}' graph asset '{_graph}' has no descriptor.");
        }

        var table = BuildLeafTable();
        ValidateContract(asset, table);
        AdoptGraph(asset, table, raiseEvent: false);
        _initialized = true;
    }

    private void Advance(BehaviorClock source, ulong step, float dt)
    {
        if (_clock != source)
        {
            return;
        }

        EnsureInitialized();
        ApplyPendingSwap();
        if (_runner is { } runner && runner.Phase != ExecutionPhase.Stopped)
        {
            runner.Step(source, step, dt);
        }
    }

    private void ApplyPendingSwap()
    {
        if (_pendingSwap is not { } pending)
        {
            return;
        }

        _pendingSwap = null;

        if (_runner is null)
        {
            // Brain was reset/uninitialized between request and apply: adopt directly.
            _graph = pending.Ref;
            AdoptGraph(pending.Asset, pending.Table, raiseEvent: true);
            _initialized = true;
            return;
        }

        var previousAsset = _activeAsset;
        ulong previousRevision = _runner.ActiveGraphRevision;

        // The candidate asset and ordinal bindings were prepared at request time. Native execution
        // keeps old mappings through abort events, then activates these mappings with the new revision.
        try
        {
            _runner.SwapGraph(pending.Asset, pending.Table, pending.PreserveState);
        }
        catch
        {
            if (_runner.ActiveGraphRevision != previousRevision)
            {
                _graph = pending.Ref;
                _activeAsset = pending.Asset;
            }

            throw;
        }

        _graph = pending.Ref;
        _activeAsset = pending.Asset;
        OnGraphChanged?.Invoke(this, new GraphChangedEventArgs(previousAsset, pending.Asset));
    }

    private void AdoptGraph(BehaviorGraphAsset asset, LeafTable table, bool raiseEvent)
    {
        // Direct adoption always constructs a fresh runner starting from the graph's initial state;
        // there is no prior runtime to preserve. State preservation across graphs is handled by the
        // deferred SwapGraph path (which honors preserveState on the running instance).
        BehaviorGuards.RequireClock(_clock, _tickInterval, _pausePolicy);
        var previousAsset = _activeAsset;
        var previousRunner = _runner;
        _runner = new BehaviorRunner(this, asset, table);
        _activeAsset = asset;
        _runner.ConfigureClock(_clock, _tickInterval, _pausePolicy);
        RebindRunnerEvents();
        previousRunner?.Dispose();

        if (raiseEvent)
        {
            OnGraphChanged?.Invoke(this, new GraphChangedEventArgs(previousAsset, asset));
        }
    }

    private void RebindRunnerEvents()
    {
        var runner = _runner;
        if (runner is null)
        {
            return;
        }

        // Events are bound once per runner instance. Native graph swaps retain this runner and its
        // handlers; only first adoption constructs and binds a new runner.
        runner.OnStateChanged += ForwardStateChanged;
        runner.OnTaskExit += ForwardTaskExit;
        runner.OnFeedback += ForwardFeedback;
    }

    private void ForwardStateChanged(object? sender, Behavior.StateChangedEventArgs e) =>
        OnStateChanged?.Invoke(this, e);

    private void ForwardTaskExit(object? sender, TaskExitEventArgs e) => OnTaskExit?.Invoke(this, e);

    private void ForwardFeedback(object? sender, FeedbackEventArgs e) => OnFeedback?.Invoke(this, e);

    private LeafTable BuildLeafTable()
    {
        var table = new LeafTable();
        if (this is ILeafProvider provider)
        {
            provider.BindLeaves(table);
        }

        return table;
    }

    private void ValidateContract(BehaviorGraphAsset asset, LeafTable table)
    {
        // The generated per-class LeafCatalog is a static member and therefore not reachable
        // polymorphically without reflection; validating the asset's required leaves against the
        // leaves actually bound into the table is the AOT-safe, equivalent check at bind time.
        List<LeafRequirement>? missing = null;
        foreach (var requirement in asset.RequiredLeaves)
        {
            if (!table.Contains(requirement.Name, requirement.Kind))
            {
                (missing ??= new List<LeafRequirement>()).Add(requirement);
            }
        }

        if (missing is not null)
        {
            throw new BehaviorContractException(GetType(), asset, missing);
        }

        if (asset.TargetBrain is { Length: > 0 } targetBrain &&
            !string.Equals(targetBrain, GetType().FullName, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"Behavior graph authored for '{targetBrain}' cannot be assigned to brain '{GetType().FullName}'.");
        }
    }

    private static BehaviorGraphAsset LoadAsset(AssetRef<BehaviorGraphAsset> graph)
    {
        if (graph.IsEmpty)
        {
            throw new InvalidOperationException("No behavior graph is assigned.");
        }

        using var handle = Assets.Load(graph);
        if (!handle.IsLoaded)
        {
            throw new InvalidOperationException(
                handle.Error ?? $"Behavior graph asset '{graph}' could not be loaded.");
        }

        return handle.Asset;
    }

    private BehaviorRunner RequireRunner() =>
        _runner ?? throw new InvalidOperationException(
            $"AgentBrain '{GetType().Name}' has no active behavior graph.");

    private readonly struct PendingSwap
    {
        public PendingSwap(
            AssetRef<BehaviorGraphAsset> @ref,
            BehaviorGraphAsset asset,
            LeafTable table,
            bool preserveState)
        {
            Ref = @ref;
            Asset = asset;
            Table = table;
            PreserveState = preserveState;
        }

        public AssetRef<BehaviorGraphAsset> Ref { get; }

        public BehaviorGraphAsset Asset { get; }

        public LeafTable Table { get; }

        public bool PreserveState { get; }
    }
}

/// <summary>Provides data for the <see cref="AgentBrain.OnGraphChanged"/> event.</summary>
public sealed class GraphChangedEventArgs : EventArgs
{
    /// <summary>Initializes a new instance of the <see cref="GraphChangedEventArgs"/> class.</summary>
    /// <param name="previousAsset">The graph asset that was previously active, or <see langword="null"/>.</param>
    /// <param name="newAsset">The graph asset now driving the brain.</param>
    public GraphChangedEventArgs(BehaviorGraphAsset? previousAsset, BehaviorGraphAsset newAsset)
    {
        ArgumentNullException.ThrowIfNull(newAsset);
        PreviousAsset = previousAsset;
        NewAsset = newAsset;
    }

    /// <summary>Gets the graph asset that was previously active, or <see langword="null"/>.</summary>
    public BehaviorGraphAsset? PreviousAsset { get; }

    /// <summary>Gets the graph asset now driving the brain.</summary>
    public BehaviorGraphAsset NewAsset { get; }
}

/// <summary>
/// Thrown when a <see cref="BehaviorGraphAsset"/> assigned to an <see cref="AgentBrain"/> references
/// leaves the brain does not define. The exception message names every missing leaf.
/// </summary>
public sealed class BehaviorContractException : InvalidOperationException
{
    /// <summary>Initializes a new instance of the <see cref="BehaviorContractException"/> class.</summary>
    /// <param name="brainType">The brain type that is missing leaves.</param>
    /// <param name="asset">The offending graph asset.</param>
    /// <param name="missingLeaves">The leaf names referenced by the asset but not bound by the brain.</param>
    public BehaviorContractException(Type brainType, BehaviorGraphAsset asset, IReadOnlyList<LeafRequirement> missingLeaves)
        : base(BuildMessage(
            brainType ?? throw new ArgumentNullException(nameof(brainType)),
            asset ?? throw new ArgumentNullException(nameof(asset)),
            RequireMissingLeaves(missingLeaves)))
    {
        BrainType = brainType;
        Asset = asset;
        MissingLeaves = RequireMissingLeaves(missingLeaves);
    }

    /// <summary>Gets the brain type that is missing leaves.</summary>
    public Type BrainType { get; }

    /// <summary>Gets the offending graph asset.</summary>
    public BehaviorGraphAsset Asset { get; }

    /// <summary>Gets the leaves referenced by the asset but not bound by the brain with the required kind.</summary>
    public IReadOnlyList<LeafRequirement> MissingLeaves { get; }

    private static IReadOnlyList<LeafRequirement> RequireMissingLeaves(IReadOnlyList<LeafRequirement>? missingLeaves)
    {
        ArgumentNullException.ThrowIfNull(missingLeaves);
        if (missingLeaves.Count == 0)
            throw new ArgumentException("Missing leaves must not be empty.", nameof(missingLeaves));
        return missingLeaves.ToArray();
    }

    private static string BuildMessage(Type brainType, BehaviorGraphAsset asset, IReadOnlyList<LeafRequirement> missingLeaves)
    {
        var names = string.Join(", ", missingLeaves.Select(static leaf => $"{leaf.Kind} '{leaf.Name}'"));
        var target = asset.TargetBrain is { Length: > 0 } authored
            ? $" (authored for '{authored}')"
            : string.Empty;
        return $"Behavior graph{target} references leaves not defined by brain '{brainType.FullName}': {names}. " +
            "Declare matching [Condition]/[Task]/[Action] methods, or assign a graph that matches this brain.";
    }
}
