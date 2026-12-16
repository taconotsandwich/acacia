using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tweening;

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
        lock (_gate)
        {
            if (!_delivered && Lease.Observe(0))
                _complete = callback;
        }
    }

    internal void OnTerminated(Action<TweenResult> callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        lock (_gate)
        {
            if (!_delivered && Lease.Observe(1))
                _terminated = callback;
        }
    }

    internal ValueTask<TweenResult?> WaitAsync(CancellationToken token)
    {
        lock (_gate)
        {
            if (Snapshot().Result is { } result)
                return ValueTask.FromResult<TweenResult?>(result);
            if (_wait is null)
            {
                _wait = new(TaskCreationOptions.RunContinuationsAsynchronously);
                try
                {
                    SubscribeRetirement();
                }
                catch
                {
                    _wait = null;
                    throw;
                }
            }
            // Registration can synchronously report a concurrent retirement.
            if (!_wait.Task.IsCompleted && token.CanBeCanceled)
            {
                var cancellations = _cancellations ??= [];
                if (!cancellations.ContainsKey(token))
                    cancellations.Add(
                        token,
                        token.UnsafeRegister(static state => ((TweenLease)state!).Control(7), Lease)
                    );
            }
            return new(_wait.Task);
        }
    }

    private unsafe void SubscribeRetirement()
    {
        var context = RuntimeGCHandle.Alloc(this);
        delegate* unmanaged[Cdecl]<IntPtr, FfiTweenSnapshot*, void> callback = &Retired;
        try
        {
            Lease.ObserveRetirement((IntPtr)callback, RuntimeGCHandle.ToIntPtr(context));
        }
        catch
        {
            context.Free();
            throw;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static unsafe void Retired(IntPtr context, FfiTweenSnapshot* snapshot)
    {
        // Native owns one notification and keeps this context alive until it.
        // No registry lookup or world access is needed, including world teardown.
        var owned = RuntimeGCHandle.FromIntPtr(context);
        var playback = (TweenPlayback)owned.Target!;
        try
        {
            playback.SettleWait(TweenSnapshot.FromNative(*snapshot).Result!.Value);
        }
        catch (Exception error)
        {
            playback._wait!.TrySetException(error);
        }
        finally
        {
            owned.Free();
        }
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
        if (cancellations is not null)
            foreach (var registration in cancellations.Values)
            {
                try
                {
                    registration.Dispose();
                }
                catch (Exception error)
                {
                    (failures ??= []).Add(error);
                }
            }
        if (failures is not null)
            _wait!.TrySetException(new AggregateException(failures));
        else
            _wait!.TrySetResult(result);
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
        TweenResult result = Snapshot().Result
            ?? throw new InvalidOperationException("A terminal notification needs a result.");
        lock (_gate)
        {
            if (_delivered)
                return;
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
            try
            {
                terminated(result);
            }
            catch (Exception error)
            {
                dispatch.Failed(Id, error);
            }
        }
    }
}
