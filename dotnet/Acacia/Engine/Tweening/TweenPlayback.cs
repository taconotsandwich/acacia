using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tweening;

public enum TweenOutcome : byte { Completed, Killed, Canceled, Replaced, TargetDestroyed, BindingInvalidated, SessionReset, ConflictRejected }
public enum TweenPlaybackState : byte { Playing, Paused, Terminated, Pending, Delayed }
public readonly struct TweenId : IEquatable<TweenId>
{
    private readonly ulong _session;
    private readonly uint _index;
    private readonly uint _generation;
    internal TweenId(ulong session, uint index, uint generation) { _session = session; _index = index; _generation = generation; }
    internal ulong Session => _session;
    internal uint Index => _index;
    internal uint Generation => _generation;
    public static TweenId Invalid => default;
    public bool IsValid => _session != 0;
    public bool Equals(TweenId other) => _session == other._session && _index == other._index && _generation == other._generation;
    public override bool Equals(object? value) => value is TweenId other && Equals(other);
    public override int GetHashCode() => HashCode.Combine(_session, _index, _generation);
    public override string ToString() => $"{_session:x16}:{_index:x8}:{_generation:x8}";
    public static bool operator ==(TweenId a, TweenId b) => a.Equals(b);
    public static bool operator !=(TweenId a, TweenId b) => !a.Equals(b);
}

public readonly record struct TweenResult(TweenId Id, TweenOutcome Outcome, double Elapsed, ulong CompletedCycles);
public readonly record struct TweenSnapshot(TweenId Id, TweenPlaybackState State, double Elapsed, double Duration,
    double Progress, double CycleProgress, bool IsReversing, ulong CompletedCycles, double TimeScale, TweenResult? Result)
{
    public double? TotalProgress => double.IsFinite(Duration) ? Progress : null;

    internal static TweenSnapshot FromNative(in FfiTweenSnapshot snapshot)
    {
        var id = new TweenId(snapshot.Session, snapshot.Index, snapshot.Generation);
        TweenResult? result = snapshot.Outcome == byte.MaxValue ? null
            : new(id, (TweenOutcome)snapshot.Outcome, snapshot.Elapsed, snapshot.CompletedCycles);
        return new(id, (TweenPlaybackState)snapshot.State, snapshot.Elapsed, snapshot.Duration,
            snapshot.Progress, snapshot.CycleProgress, snapshot.IsReversing != 0,
            snapshot.CompletedCycles, snapshot.TimeScale, result);
    }
}

internal abstract class NativeTweenHandle : SafeHandle
{
    private readonly ulong _id;

    protected NativeTweenHandle(ulong id) : base(IntPtr.Zero, true)
    {
        _id = id;
        if (id != 0) SetHandle(new IntPtr(1));
    }

    internal ulong Id => _id;

    public sealed override bool IsInvalid => _id == 0;

    protected void Acquire(out bool retained)
    {
        retained = false;
        DangerousAddRef(ref retained);
    }
}

internal sealed class TweenLease : NativeTweenHandle
{
    internal TweenLease(ulong id) : base(id) { }
    protected override bool ReleaseHandle() => NativeMethods.acacia_tween_lease_release(Id) == StatusCode.Ok;

    internal unsafe FfiTweenSnapshot Read()
    {
        bool retained = false;
        try
        {
            Acquire(out retained);
            FfiTweenSnapshot snapshot = default;
            Check(NativeMethods.acacia_tween_lease_snapshot(Id, (IntPtr)(&snapshot)));
            return snapshot;
        }
        finally { if (retained) DangerousRelease(); }
    }

    internal void Control(byte operation)
    {
        bool retained = false;
        try
        {
            Acquire(out retained);
            Check(NativeMethods.acacia_tween_lease_control(Id, operation));
        }
        finally { if (retained) DangerousRelease(); }
    }

    internal unsafe bool Observe(byte kind)
    {
        bool retained = false;
        try
        {
            Acquire(out retained);
            byte applied = 0;
            Check(NativeMethods.acacia_tween_lease_observe(Id, kind, (IntPtr)(&applied)));
            return applied != 0;
        }
        finally { if (retained) DangerousRelease(); }
    }

    internal void ObserveRetirement(IntPtr callback, IntPtr context)
    {
        bool retained = false;
        try
        {
            Acquire(out retained);
            Check(NativeMethods.acacia_tween_lease_wait(Id, callback, context));
        }
        finally { if (retained) DangerousRelease(); }
    }

    internal static void Check(StatusCode status)
    {
        if (CaptureError(status) is { } error) throw error;
    }

    internal static Exception? CaptureError(StatusCode status)
    {
        if (status == StatusCode.Ok) return null;
        byte error = NativeMethods.acacia_tween_last_error();
        string message = NativeErrors.Describe("Tween playback operation failed", status);
        return error <= (byte)TweenError.InitializationMismatch
            ? new TweenException((TweenError)error, $"{(TweenError)error}: {message}")
            : new InvalidOperationException(message);
    }
}

/// <summary>Reads and controls a playback by identity through the active world.</summary>
internal static class TweenNativePlayback
{
    internal static unsafe bool TryRead(TweenId id, out FfiTweenSnapshot snapshot)
    {
        snapshot = default;
        byte found = 0;
        fixed (FfiTweenSnapshot* output = &snapshot)
            TweenLease.Check(NativeMethods.acacia_tween_playback_snapshot(id.Session, id.Index, id.Generation, (IntPtr)output, (IntPtr)(&found)));
        return found != 0;
    }

    internal static void Control(TweenId id, byte operation, double value = 0) =>
        TweenLease.Check(NativeMethods.acacia_tween_playback_control(id.Session, id.Index, id.Generation, operation, value));
}

/// <summary>The managed side of one observed playback, created on first observation.</summary>
internal sealed class TweenPlayback(TweenId id)
{
    private readonly object _gate = new();
    internal TweenLease Lease { get; private set; } = null!;
    internal TweenId Id { get; } = id;
    private Action? _complete;
    private Action<TweenResult>? _terminated;
    private TaskCompletionSource<TweenResult?>? _wait;
    private Dictionary<CancellationToken, CancellationTokenRegistration>? _cancellations;
    private bool _delivered;

    internal void Attach(ulong lease) => Lease = new(lease);

    internal TweenSnapshot Snapshot() => TweenSnapshot.FromNative(Lease.Read());

    internal void OnComplete(Action callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        lock (_gate) { if (!_delivered && Lease.Observe(0)) _complete = callback; }
    }

    internal void OnTerminated(Action<TweenResult> callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        lock (_gate) { if (!_delivered && Lease.Observe(1)) _terminated = callback; }
    }

    internal ValueTask<TweenResult?> WaitAsync(CancellationToken token)
    {
        lock (_gate)
        {
            if (Snapshot().Result is { } result) return ValueTask.FromResult<TweenResult?>(result);
            if (_wait is null)
            {
                _wait = new(TaskCreationOptions.RunContinuationsAsynchronously);
                try { SubscribeRetirement(); }
                catch { _wait = null; throw; }
            }
            // Registration can synchronously report a concurrent retirement.
            if (!_wait.Task.IsCompleted && token.CanBeCanceled)
            {
                var cancellations = _cancellations ??= [];
                if (!cancellations.ContainsKey(token))
                    cancellations.Add(token, token.UnsafeRegister(static state => ((TweenLease)state!).Control(7), Lease));
            }
            return new(_wait.Task);
        }
    }

    private unsafe void SubscribeRetirement()
    {
        var context = RuntimeGCHandle.Alloc(this);
        delegate* unmanaged[Cdecl]<IntPtr, FfiTweenSnapshot*, void> callback = &Retired;
        try { Lease.ObserveRetirement((IntPtr)callback, RuntimeGCHandle.ToIntPtr(context)); }
        catch { context.Free(); throw; }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static unsafe void Retired(IntPtr context, FfiTweenSnapshot* snapshot)
    {
        // Native owns one notification and keeps this context alive until it.
        // No registry lookup or world access is needed, including world teardown.
        var owned = RuntimeGCHandle.FromIntPtr(context);
        var playback = (TweenPlayback)owned.Target!;
        try { playback.SettleWait(TweenSnapshot.FromNative(*snapshot).Result!.Value); }
        catch (Exception error) { playback._wait!.TrySetException(error); }
        finally { owned.Free(); }
    }

    private void SettleWait(TweenResult result)
    {
        Dictionary<CancellationToken, CancellationTokenRegistration>? cancellations;
        lock (_gate)
        {
            cancellations = _cancellations;
            _cancellations = null;
        }
        List<Exception>? failures = null;
        if (cancellations is not null) foreach (var registration in cancellations.Values)
        {
            try { registration.Dispose(); }
            catch (Exception error) { (failures ??= []).Add(error); }
        }
        if (failures is not null) _wait!.TrySetException(new AggregateException(failures));
        else _wait!.TrySetResult(result);
    }

    internal void Abandon()
    {
        Lease.Control(8);
        TweenDispatchState dispatch = default;
        Deliver(true, ref dispatch, true);
        dispatch.ThrowFailures();
    }

    internal void Deliver(bool suppressCompletion, ref TweenDispatchState dispatch, bool suppressTermination = false)
    {
        Action? complete;
        Action<TweenResult>? terminated;
        TweenResult result = Snapshot().Result ?? throw new InvalidOperationException("A terminal notification needs a result.");
        lock (_gate)
        {
            if (_delivered) return;
            _delivered = true;
            complete = _complete;
            terminated = _terminated;
            _complete = null;
            _terminated = null;
        }
        dispatch.Released += (complete is null ? 0u : 1u) + (terminated is null ? 0u : 1u);
        if (!suppressCompletion && result.Outcome == TweenOutcome.Completed && complete is not null)
            dispatch.Invoke(Id, complete);
        if (!suppressTermination && terminated is not null)
        {
            dispatch.Invoked++;
            try { terminated(result); }
            catch (Exception error) { dispatch.Failed(Id, error); }
        }
    }
}
