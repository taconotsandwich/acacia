using System.Runtime.InteropServices;

namespace Acacia.Engine.Tweening;

public readonly record struct TweenCallbackFailure(TweenId Playback, string Message);
public readonly record struct TweenDispatchReport(uint Invoked, uint Released, IReadOnlyList<TweenCallbackFailure> Failures);

internal struct TweenDispatchState
{
    internal uint Invoked;
    internal uint Released;
    internal List<Exception>? Exceptions;
    private List<TweenCallbackFailure>? _failures;
    internal readonly TweenDispatchReport Report => new(Invoked, Released, _failures is null ? Array.Empty<TweenCallbackFailure>() : _failures);

    internal void Failed(TweenId playback, Exception error)
    {
        (Exceptions ??= []).Add(error);
        (_failures ??= []).Add(new(playback, error.Message));
    }

    internal void Invoke(TweenId playback, Action callback)
    {
        Invoked++;
        try { callback(); }
        catch (Exception error) { Failed(playback, error); }
    }

    internal readonly void ThrowFailures(Exception? operationError = null)
    {
        if (Exceptions is { Count: > 0 })
        {
            if (operationError is not null) Exceptions.Insert(0, operationError);
            throw new AggregateException(operationError is null
                ? "Tween callback dispatch failed." : "Tween advancement and callback dispatch failed.", Exceptions);
        }
        if (operationError is not null) throw operationError;
    }
}

internal static class TweenDispatch
{
    [ThreadStatic] private static bool _dispatching;
    [ThreadStatic] private static ulong _epoch;
    private const int BatchSize = 64;

    internal static unsafe TweenDispatchState Run(bool dispatchNative = true, bool reset = false)
    {
        TweenDispatchState state = default;
        if (_dispatching && !reset) return state;
        bool wasDispatching = _dispatching;
        _dispatching = true;
        if (reset) _epoch++;
        ulong epoch = _epoch;
        try
        {
            if (dispatchNative) Native(ref state, reset);
            uint remaining = 0;
            TweenLease.Check(NativeMethods.acacia_tween_drain_completions(IntPtr.Zero, 0, (IntPtr)(&remaining)));
            Span<FfiTweenCompleted> buffer = stackalloc FfiTweenCompleted[BatchSize];
            while (remaining != 0)
            {
                uint count = 0;
                uint requested = Math.Min(remaining, (uint)buffer.Length);
                fixed (FfiTweenCompleted* pointer = buffer)
                    TweenLease.Check(NativeMethods.acacia_tween_drain_completions((IntPtr)pointer, requested, (IntPtr)(&count)));
                if (count == 0) break;
                Batch(buffer[..checked((int)count)], ref state);
                remaining -= count;
                if (_epoch != epoch) break;
            }
        }
        finally { _dispatching = wasDispatching; }
        return state;
    }

    private static unsafe void Native(ref TweenDispatchState state, bool reset)
    {
        FfiTweenDispatchReport report = default;
        TweenLease.Check(reset ? NativeMethods.acacia_tween_reset_dispatch((IntPtr)(&report))
            : NativeMethods.acacia_tween_drain_callbacks((IntPtr)(&report)));
        try
        {
            state.Invoked += report.Invoked;
            state.Released += report.Released;
            for (uint i = 0; i < report.FailureCount; i++)
            {
                FfiTweenCallbackFailure failure = default;
                TweenLease.Check(NativeMethods.acacia_tween_callback_failure(report.Failures, i, (IntPtr)(&failure)));
                var id = new TweenId(failure.Session, failure.Index, failure.Generation);
                string message = Marshal.PtrToStringUTF8(failure.Message, checked((int)failure.MessageLength)) ?? "Native tween callback failed.";
                state.Failed(id, new InvalidOperationException(message));
            }
        }
        finally
        {
            if (report.Failures != IntPtr.Zero)
                TweenLease.Check(NativeMethods.acacia_tween_callback_failures_release(report.Failures));
        }
    }

    internal static void Batch(ReadOnlySpan<FfiTweenCompleted> records, ref TweenDispatchState state)
    {
        foreach (var record in records)
        {
            if (!TweenCallbackRegistry.TryGet(record.CallbackId, record.Invoke is not (2 or 5), out var entry)) continue;
            if (record.Invoke == 5)
            {
                if (entry.Suppressed) continue;
                state.Invoked++;
                try
                {
                    if (entry.Output is not { } output) throw new InvalidOperationException("Invalid tween output registration.");
                    output.Invoke(record.ValueShape, new(record.ValueX, record.ValueY, record.ValueZ, record.ValueW));
                }
                catch (Exception error) { state.Failed(entry.Owner, error); }
                continue;
            }
            if (entry.Playback is { } playback)
            {
                try { playback.Deliver(entry.Suppressed || record.Invoke == 3, ref state, record.Invoke == 0); }
                catch (Exception error) { state.Failed(entry.Owner, error); }
                continue;
            }
            if (record.Invoke != 2) state.Released++;
            if (record.Invoke == 0 || entry.Suppressed) continue;
            if (record.Invoke is < 1 or > 4)
                state.Failed(entry.Owner, new InvalidOperationException("Invalid tween notification disposition."));
            else if (entry.Callback is { } callback) state.Invoke(entry.Owner, callback);
        }
    }
}
