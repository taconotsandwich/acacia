#nullable enable

using System;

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
public sealed partial class BehaviorRunner : IDisposable
{
    private readonly BehaviorOwnerIdentity _owner;
    private ulong _handle;
    private BehaviorGraphBinding _active;
    private LeafTable _leafTable;
    private LayerStatus _status = LayerStatus.Running;
    private bool _leafJustEntered;
    private bool _driving;
    private bool _disposed;

    /// <summary>Creates a native behavior instance owned by an attached script.</summary>
    /// <param name="owner">The attached script whose ECS identity owns the runtime.</param>
    /// <param name="descriptor">The immutable graph descriptor to compile.</param>
    /// <param name="leaves">The delegates used to satisfy the graph's leaf requirements.</param>
    public BehaviorRunner(
        AcaciaScript owner,
        BehaviorGraphDescriptor descriptor,
        LeafTable leaves)
        : this(
            BehaviorOwnerIdentity.Capture(owner),
            BehaviorGraphBinding.Create(CreateAsset(descriptor), leaves, revision: 1))
    {
    }

    internal BehaviorRunner(
        AcaciaScript owner,
        BehaviorGraphAsset asset,
        LeafTable leaves)
        : this(
            BehaviorOwnerIdentity.Capture(owner),
            BehaviorGraphBinding.Create(asset, leaves, revision: 1))
    {
    }

    private BehaviorRunner(BehaviorOwnerIdentity owner, BehaviorGraphBinding initial)
    {
        _owner = owner;
        _active = initial;
        _leafTable = initial.SourceLeaves;
        _handle = CreateNative(owner, initial.GraphBytes);
    }

    /// <summary>Raised after an FSM region changes state.</summary>
    public event EventHandler<StateChangedEventArgs>? OnStateChanged;

    /// <summary>Invoked when a running leaf is torn down before completing.</summary>
    public event Action<string>? OnLeafAbort;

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

    /// <summary>Gets the descriptor whose revision is currently active in native execution.</summary>
    public BehaviorGraphDescriptor Descriptor => _active.Descriptor;

    internal ulong ActiveGraphRevision => _active.Revision;

    /// <summary>Advances native graph execution by one tick.</summary>
    public void Tick(float dt)
    {
        BehaviorGuards.RequireDeltaTime(dt, nameof(dt));
        RequireMutable();
        Drive(TickNative(dt));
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

    /// <summary>Resets native execution, aborting running leaves and clearing runtime state.</summary>
    public void Reset()
    {
        RequireMutable();
        Drive(ResetNative());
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
            NextRevision());
        return SwapPrepared(candidate, preserveState);
    }

    internal bool SwapGraph(
        BehaviorGraphAsset asset,
        LeafTable leaves,
        bool preserveState = false)
    {
        RequireMutable();
        var candidate = BehaviorGraphBinding.Create(asset, leaves, NextRevision());
        return SwapPrepared(candidate, preserveState);
    }

    /// <summary>Captures a strict native snapshot of the current behavior runtime.</summary>
    public BehaviorSnapshot CaptureSnapshot()
    {
        RequireNotDisposed();
        byte[] payload = CopySnapshotNative();
        return BehaviorSnapshotParser.Parse(payload, _active.Revision);
    }

    /// <summary>Destroys the native instance if it is still attached.</summary>
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        if (_driving)
        {
            throw new InvalidOperationException(
                "A behavior runner cannot be disposed from one of its suspended callbacks.");
        }

        _disposed = true;
        _leafJustEntered = false;
        ulong handle = _handle;
        _handle = 0;

        StatusCode status = DestroyNative(handle);
        if (status != StatusCode.Ok &&
            status != StatusCode.InvalidHandle &&
            status != StatusCode.EntityDead)
        {
            throw NativeFailure("Native behavior destroy failed", status);
        }

        GC.SuppressFinalize(this);
    }

    private bool SwapPrepared(BehaviorGraphBinding candidate, bool preserveState)
    {
        Drive(SwapNative(candidate.GraphBytes, preserveState), candidate);
        if (!ReferenceEquals(_active, candidate))
        {
            throw new InvalidOperationException(
                "Native behavior swap completed without activating the candidate graph revision.");
        }

        return true;
    }

    private ulong NextRevision() => checked(_active.Revision + 1);

    private void RequireMutable()
    {
        RequireNotDisposed();
        if (_driving)
        {
            throw new InvalidOperationException(
                "A behavior runner cannot begin another operation from a suspended callback.");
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

    private static InvalidOperationException NativeFailure(string message, StatusCode status) =>
        new(NativeErrors.Describe(message, status));
}
