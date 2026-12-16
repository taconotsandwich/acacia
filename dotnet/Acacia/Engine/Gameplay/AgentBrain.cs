#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;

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
public abstract partial class AgentBrain : AcaciaScript, IUpdate, IFixedUpdate, IOnEnable, IOnDisable, IOnDestroy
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

    /// <summary>
    /// Raised once for every task that started, when that activation ends (forwarded from the runner).
    /// </summary>
    public event EventHandler<TaskExitEventArgs>? OnTaskExit;

    /// <summary>
    /// Raised for each posted outcome at the start of the evaluation that receives it (forwarded from the runner).
    /// </summary>
    public event EventHandler<FeedbackEventArgs>? OnFeedback;

    /// <summary>
    /// Gets or sets the assigned graph asset reference. Assigning routes through <see cref="SetGraph"/>.
    /// </summary>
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

    /// <summary>
    /// Gets the current state of the root FSM region, or <see langword="null"/> before the first tick / for a BT root.
    /// </summary>
    public string? CurrentState => _runner?.CurrentState;

    /// <summary>Gets the previous state of the root FSM region, or <see langword="null"/>.</summary>
    public string? PreviousState => _runner?.PreviousState;

    /// <summary>
    /// Gets the root region's most recently reported status, or <see cref="LayerStatus.Running"/> before the first
    /// tick.
    /// </summary>
    public LayerStatus Status => _runner?.Status ?? LayerStatus.Running;

    /// <summary>
    /// Gets whether the execution can still advance, or <see cref="ExecutionPhase.Active"/> before initialization.
    /// </summary>
    public ExecutionPhase Phase => _runner?.Phase ?? ExecutionPhase.Active;

    /// <summary>Gets whether ticks are frozen by <see cref="Pause"/>.</summary>
    public bool IsPaused => _runner?.IsPaused ?? false;

    /// <summary>Gets the clock that owns this brain's execution.</summary>
    public BehaviorClock Clock => _clock;

    /// <summary>Gets how many steps of an automatic clock make one evaluation.</summary>
    public uint TickInterval => _tickInterval;

    /// <summary>
    /// Gets this instance's stable offset within <see cref="TickInterval"/>, or zero before initialization.
    /// </summary>
    public uint TickPhase => _runner?.TickPhase ?? 0;

    /// <summary>Gets what happens to the time that passes while this brain is paused.</summary>
    public PausePolicy PausePolicy => _pausePolicy;

    /// <summary>
    /// Gets how many ticks were refused because another source owns the clock or the step already advanced.
    /// </summary>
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

    /// <summary>
    /// Advances a manually driven brain by one evaluation, after applying any pending deferred graph swap.
    /// </summary>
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
    /// <param name="tickInterval">
    /// How many steps make one evaluation. A manual clock always evaluates, so it must be 1.
    /// </param>
    /// <param name="pausePolicy">What happens to the time that passes while paused.</param>
    public void ConfigureClock(BehaviorClock clock, uint tickInterval = 1, PausePolicy pausePolicy = PausePolicy.Freeze)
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
        if (_runner is { } runner && runner.TryGetPhase(out ExecutionPhase phase) && phase == ExecutionPhase.Active)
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
    /// <exception cref="ArgumentException">
    /// The region is unknown, is not an FSM, or the state is not registered.
    /// </exception>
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

    /// <summary>
    /// Ends every activation and stops the execution until <see cref="Reset"/> or a graph replacement.
    /// </summary>
    /// <exception cref="InvalidOperationException">The brain has no graph.</exception>
    public void Stop()
    {
        EnsureInitialized();
        _stoppedByDisable = false;
        RequireRunner().Stop();
    }

    /// <summary>Captures a debugging snapshot of the current runtime.</summary>
    /// <exception cref="InvalidOperationException">The brain has no graph.</exception>
    internal BehaviorSnapshot CaptureSnapshot()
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
            throw new InvalidOperationException(
                $"AgentBrain.SetGraph rejected graph '{graph}': the asset has no descriptor."
            );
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
            throw new InvalidOperationException($"AgentBrain '{GetType().Name}' has no behavior graph assigned.");
        }

        var asset = LoadAsset(_graph);
        if (asset.Descriptor is null)
        {
            throw new InvalidOperationException(
                $"AgentBrain '{GetType().Name}' graph asset '{_graph}' has no descriptor."
            );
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

    private BehaviorRunner RequireRunner() =>
        _runner ?? throw new InvalidOperationException($"AgentBrain '{GetType().Name}' has no active behavior graph.");
}
