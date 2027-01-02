#nullable enable

using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Behavior;

/// <summary>
/// Drives an ECS-resident native behavior graph for an attached <see cref="AcaciaScript"/> and
/// dispatches native leaf requests to delegates in a <see cref="LeafTable"/>.
/// </summary>
/// <remarks>
/// Graph topology is authored as immutable managed descriptors, but execution state, timers, and
/// suspended continuations are owned by the native ECS runtime. Managed callbacks run only after
/// the native call has returned, so leaves may safely access ECS components on their owner.
/// </remarks>
internal sealed partial class BehaviorRunner : IDisposable
{
    private readonly BehaviorOwnerIdentity _owner;
    private readonly Blackboard _blackboard;
    private readonly BehaviorTaskActivations _activations = new();
    private ulong _handle;
    private BehaviorGraphBinding _active;
    private LeafTable _leafTable;
    private LayerStatus _status = LayerStatus.Running;
    private bool _leafJustEntered;
    private ExecutionId _leafExecution;
    private float _leafDeltaTime;
    private bool _driving;
    private bool _disposed;

    /// <summary>Creates a native behavior instance owned by an attached script.</summary>
    /// <param name="owner">The attached script whose ECS identity owns the runtime.</param>
    /// <param name="descriptor">The immutable graph descriptor to compile.</param>
    /// <param name="leaves">The delegates used to satisfy the graph's leaf requirements.</param>
    public BehaviorRunner(AcaciaScript owner, BehaviorGraphDescriptor descriptor, LeafTable leaves)
        : this(
            BehaviorOwnerIdentity.Capture(owner),
            BehaviorGraphBinding.Create(CreateAsset(descriptor), leaves, revision: 1, owner.GetType()),
            new Blackboard()
        ) { }

    internal BehaviorRunner(AcaciaScript owner, BehaviorGraphAsset asset, LeafTable leaves, Blackboard blackboard)
        : this(
            BehaviorOwnerIdentity.Capture(owner),
            BehaviorGraphBinding.Create(asset, leaves, revision: 1, owner.GetType()),
            blackboard
        ) { }

    private BehaviorRunner(BehaviorOwnerIdentity owner, BehaviorGraphBinding initial, Blackboard blackboard)
    {
        _owner = owner;
        _blackboard = blackboard;
        _active = initial;
        _leafTable = initial.SourceLeaves;
        _handle = CreateNative(owner, initial.GraphBytes);
    }

    /// <summary>Raised after an FSM region changes state.</summary>
    public event EventHandler<StateChangedEventArgs>? OnStateChanged;

    /// <summary>Raised once for every task that started, when that activation ends for any reason.</summary>
    public event EventHandler<TaskExitEventArgs>? OnTaskExit;

    /// <summary>
    /// Raised for each posted outcome at the start of the evaluation that receives it. A handler that
    /// throws abandons that tick; the outcomes it had not reached and the tick's time wait for the next.
    /// </summary>
    public event EventHandler<FeedbackEventArgs>? OnFeedback;

    /// <summary>Gets the root FSM's current state from the native runtime.</summary>
    public string? CurrentState => QueryState().CurrentState;

    /// <summary>Gets the root FSM's previous state from the native runtime.</summary>
    public string? PreviousState => QueryState().PreviousState;

    /// <summary>Gets the root region's current status from the native runtime.</summary>
    public LayerStatus Status
    {
        get
        {
            _status = QueryState().Status;
            return _status;
        }
    }

    /// <summary>
    /// Gets whether the task delegate currently being invoked became active on this tick.
    /// </summary>
    public bool LeafJustEntered => _leafJustEntered;

    /// <summary>
    /// Gets the identity of the activation the leaf currently being invoked runs for: the task's own,
    /// or the FSM state's for its actions and conditions. The default when there is none.
    /// </summary>
    public ExecutionId LeafExecution => _leafExecution;

    /// <summary>
    /// Gets the time the evaluation running the current leaf covers, including steps a lower tick rate
    /// skipped. Zero for a leaf that runs outside an evaluation, such as a teardown exit action.
    /// </summary>
    public float LeafDeltaTime => _leafDeltaTime;

    /// <summary>Gets whether the execution can still advance.</summary>
    public ExecutionPhase Phase => QueryState().Phase;

    /// <summary>Gets whether ticks are currently frozen by <see cref="Pause"/>.</summary>
    public bool IsPaused => QueryState().IsPaused;

    /// <summary>Gets the clock that owns this execution.</summary>
    public BehaviorClock Clock => QueryState().Clock;

    /// <summary>Gets how many steps of an automatic clock make one evaluation.</summary>
    public uint TickInterval => QueryState().TickInterval;

    /// <summary>Gets this instance's stable offset within <see cref="TickInterval"/>.</summary>
    public uint TickPhase => QueryState().TickPhase;

    /// <summary>Gets what happens to the time that passes while this execution is paused.</summary>
    public PausePolicy PausePolicy => QueryState().PausePolicy;

    /// <summary>
    /// Gets how many ticks were refused because another source owns the clock or the step already advanced.
    /// </summary>
    public uint RejectedTicks => QueryState().RejectedTicks;

    /// <summary>Gets how many accepted outcomes were dropped because their activation ended before delivery.</summary>
    public uint DroppedFeedback => QueryState().DroppedFeedback;

    /// <summary>Gets the descriptor whose revision is currently active in native execution.</summary>
    public BehaviorGraphDescriptor Descriptor => _active.Descriptor;

    internal ulong ActiveGraphRevision => _active.Revision;

    /// <summary>Advances an execution whose clock is <see cref="BehaviorClock.Manual"/> by one evaluation.</summary>
    /// <exception cref="InvalidOperationException">
    /// Another clock owns this execution. The refusal is also counted in <see cref="RejectedTicks"/>.
    /// </exception>
    public void Tick(float dt)
    {
        BehaviorGuards.RequireDeltaTime(dt, nameof(dt));
        RequireMutable();
        Drive(TickNative(dt));
    }

    /// <summary>
    /// Advances an execution from the automatic clock that owns it. Each <paramref name="step"/> of that
    /// clock's own counter advances at most once, and a step the tick rate skips only banks its time.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// Another clock owns this execution or the step already advanced. The refusal is also counted in
    /// <see cref="RejectedTicks"/>.
    /// </exception>
    public void Step(BehaviorClock clock, ulong step, float dt)
    {
        global::Acacia.Engine.EnumGuards.ThrowIfUndefined(clock, nameof(clock));
        BehaviorGuards.RequireDeltaTime(dt, nameof(dt));
        RequireMutable();
        Drive(StepNative(clock, step, dt));
    }

    /// <summary>
    /// Assigns the clock that owns this execution. The configuration survives restarts and graph
    /// replacement, and the tick phase comes from the owner so the instance stays on the same steps.
    /// </summary>
    /// <param name="clock">The only source allowed to advance the execution.</param>
    /// <param name="tickInterval">
    /// How many steps make one evaluation. A manual clock always evaluates, so it must be 1.
    /// </param>
    /// <param name="pausePolicy">What happens to the time that passes while paused.</param>
    public void ConfigureClock(BehaviorClock clock, uint tickInterval = 1, PausePolicy pausePolicy = PausePolicy.Freeze)
    {
        BehaviorGuards.RequireClock(clock, tickInterval, pausePolicy);
        RequireMutable();
        ConfigureClockNative(clock, tickInterval, pausePolicy);
    }

    /// <summary>
    /// Queues an outcome for an activation, to be delivered through <see cref="OnFeedback"/> at the start
    /// of a later evaluation. Posting never runs the graph, so it is safe from anywhere, including a leaf.
    /// </summary>
    /// <param name="execution">The activation, as <see cref="LeafExecution"/> reported it.</param>
    /// <param name="kind">The sender's outcome kind.</param>
    /// <param name="value">The sender's outcome value.</param>
    public FeedbackResult PostFeedback(ExecutionId execution, FeedbackKind kind, ulong value)
    {
        RequireNotDisposed();
        StatusCode status = PostFeedbackNative(execution.Value, kind.Value, value, out byte result);
        if (status == StatusCode.InvalidHandle || status == StatusCode.EntityDead)
        {
            return FeedbackResult.StaleExecution;
        }

        ThrowIfNativeFailed(status, "Native behavior feedback post failed");
        return ReadFeedbackResult(result);
    }

    /// <summary>
    /// Binds a target to an entity, for the engine tasks whose <c>Target</c> field names it. It runs
    /// nothing, so it is safe from anywhere, including a leaf.
    /// </summary>
    public void BindTarget(TaskTarget target, Entity entity)
    {
        BehaviorGuards.RequireBindableTarget(target, nameof(target));
        RequireNotDisposed();
        BindTargetNative(target, entity);
    }

    /// <summary>Forgets the entity a target names.</summary>
    public void UnbindTarget(TaskTarget target)
    {
        BehaviorGuards.RequireBindableTarget(target, nameof(target));
        RequireNotDisposed();
        BindTargetNative(target, default);
    }

    /// <summary>Forces the root FSM region to a state.</summary>
    public void ForceState(string state)
    {
        BehaviorGuards.RequireName(state, nameof(state));
        ForceState(_active.Descriptor.RootRegion, state);
    }

    /// <summary>Forces an active named FSM region to a state.</summary>
    public void ForceState(string region, string state)
    {
        BehaviorGuards.RequireName(region, nameof(region));
        BehaviorGuards.RequireName(state, nameof(state));
        RequireMutable();
        Drive(ForceStateNative(region, state));
    }

    /// <summary>
    /// Restarts execution: tears down every activation, then begins again from the initial state with
    /// new identities. A stopped or finished execution becomes active again.
    /// </summary>
    public void Reset()
    {
        RequireMutable();
        Drive(ResetNative());
    }

    /// <summary>
    /// Freezes the execution: ticks evaluate nothing, every activation stays alive, and
    /// <see cref="PausePolicy"/> decides what the passing time is worth.
    /// </summary>
    public void Pause()
    {
        RequireMutable();
        SetPausedNative(true);
    }

    /// <summary>Continues the same execution after <see cref="Pause"/>.</summary>
    public void Resume()
    {
        RequireMutable();
        SetPausedNative(false);
    }

    /// <summary>
    /// Ends every activation and stops the execution. Ticking a stopped execution fails until
    /// <see cref="Reset"/> or a graph replacement starts a new one.
    /// </summary>
    public void Stop()
    {
        RequireMutable();
        ThrowIfNativeFailed(StopNative(ExitCause.Cancelled, out FfiBehaviorYield next), "Native behavior stop failed");
        Drive(next);
    }

    /// <summary>
    /// Stops the execution for an owner lifecycle change. An owner the native side already retired has
    /// released its execution without reporting exits, so only its typed tasks are left to end.
    /// </summary>
    internal void StopIfOwnerLive(ExitCause cause)
    {
        RequireMutable();
        StatusCode status = StopNative(cause, out FfiBehaviorYield next);
        if (status == StatusCode.InvalidHandle || status == StatusCode.EntityDead)
        {
            ExitActivations(ExitCause.OwnerLost);
            RethrowExitFailures();
            return;
        }

        ThrowIfNativeFailed(status, "Native behavior stop failed");
        Drive(next);
    }

    /// <summary>Reads the phase unless the native side already retired the owner.</summary>
    internal bool TryGetPhase(out ExecutionPhase phase)
    {
        RequireNotDisposed();
        StatusCode status = GetStateNative(out FfiBehaviorState state);
        if (status == StatusCode.InvalidHandle || status == StatusCode.EntityDead)
        {
            phase = default;
            return false;
        }

        ThrowIfNativeFailed(status, "Native behavior state query failed");
        phase = ReadPhase(state.Phase);
        return true;
    }

    /// <summary>
    /// Replaces the native graph, optionally re-entering a same-named root FSM state.
    /// </summary>
    public bool SwapGraph(BehaviorGraphDescriptor descriptor, bool preserveState = false)
    {
        RequireMutable();
        var candidate = BehaviorGraphBinding.Create(
            CreateAsset(descriptor),
            _leafTable,
            NextRevision(),
            _owner.OwnerType
        );
        return SwapPrepared(candidate, preserveState);
    }

    internal bool SwapGraph(BehaviorGraphAsset asset, LeafTable leaves, bool preserveState = false)
    {
        RequireMutable();
        var candidate = BehaviorGraphBinding.Create(asset, leaves, NextRevision(), _owner.OwnerType);
        return SwapPrepared(candidate, preserveState);
    }

    /// <summary>Captures a strict native snapshot of the current behavior runtime.</summary>
    public BehaviorSnapshot CaptureSnapshot()
    {
        RequireNotDisposed();
        byte[] payload = CopySnapshotNative();
        return BehaviorSnapshotParser.Parse(payload, _active.Revision);
    }

    /// <summary>Stops the execution and destroys the native instance if it is still attached.</summary>
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        if (_driving)
        {
            throw new AgentBrainException(
                AgentBrainError.Dispatching,
                "A behavior runner cannot be disposed from one of its suspended callbacks."
            );
        }

        try
        {
            StopIfOwnerLive(ExitCause.Cancelled);
        }
        finally
        {
            _disposed = true;
            _leafJustEntered = false;
            ulong handle = _handle;
            _handle = 0;

            // Only a stop that failed partway leaves anything here.
            ExitActivations(ExitCause.Cancelled);
            StatusCode status = DestroyNative(handle);
            if (status != StatusCode.Ok && status != StatusCode.InvalidHandle && status != StatusCode.EntityDead)
            {
                throw NativeFailure("Native behavior destroy failed", status);
            }

            GC.SuppressFinalize(this);
            RethrowExitFailures();
        }
    }

    private bool SwapPrepared(BehaviorGraphBinding candidate, bool preserveState)
    {
        Drive(SwapNative(candidate.GraphBytes, preserveState), candidate);
        if (!ReferenceEquals(_active, candidate))
        {
            throw new InvalidOperationException(
                "Native behavior swap completed without activating the candidate graph revision."
            );
        }

        return true;
    }

    private ulong NextRevision() => checked(_active.Revision + 1);

    private void RequireMutable()
    {
        RequireNotDisposed();
        if (_driving)
        {
            throw new AgentBrainException(
                AgentBrainError.Dispatching,
                "A behavior runner cannot begin another operation from a suspended callback."
            );
        }
    }

    private void RequireNotDisposed()
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
    }

    private static BehaviorGraphAsset CreateAsset(BehaviorGraphDescriptor descriptor)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        return new BehaviorGraphAsset(descriptor);
    }

    private static InvalidOperationException NativeFailure(string message, StatusCode status)
    {
        (RefusalKind Kind, byte Error)? refusal = NativeErrors.TakeRefusal();
        string text = NativeErrors.Describe(message, status);
        return refusal is { Kind: RefusalKind.AgentBrain } refused
            ? new AgentBrainException((AgentBrainError)refused.Error, text)
            : new InvalidOperationException(text);
    }
}
