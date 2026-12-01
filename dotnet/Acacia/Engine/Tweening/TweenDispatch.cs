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
    [ThreadStatic] private static bool _hasScopedState;
    [ThreadStatic] private static TweenDispatchState _scopedState;

    internal static unsafe TweenDispatchState Run(bool dispatchNative = true, bool reset = false)
    {
        TweenDispatchState state = default;
        if (_dispatching && !reset) return state;
        bool wasDispatching = _dispatching;
        bool hadScopedState = _hasScopedState;
        TweenDispatchState previousState = _scopedState;
        _dispatching = true;
        if (reset) _epoch++;
        ulong epoch = _epoch;
        _scopedState = default;
        _hasScopedState = true;
        try
        {
            if (dispatchNative) Native(ref _scopedState, reset);
            EngineEventDispatcher.DrainAndDispatch(
                EngineEventBlock.TweenMask,
                static expected => _epoch != expected,
                epoch);
            state = _scopedState;
        }
        finally
        {
            _dispatching = wasDispatching;
            _scopedState = previousState;
            _hasScopedState = hadScopedState;
        }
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

    internal static void DeliverEngineEvent(in FfiEngineEvent evt, ref TweenDispatchState? fallbackState)
    {
        if (_hasScopedState)
        {
            DeliverOne(in evt, ref _scopedState);
            return;
        }
        TweenDispatchState state = fallbackState ?? default;
        DeliverOne(in evt, ref state);
        fallbackState = state;
    }

    internal static void Batch(ReadOnlySpan<FfiEngineEvent> records, ref TweenDispatchState state)
    {
        foreach (ref readonly var record in records)
            DeliverOne(in record, ref state);
    }

    private static void DeliverOne(in FfiEngineEvent evt, ref TweenDispatchState state)
    {
        switch (evt.EventId)
        {
            case EngineEventId.TweenOutput:
            {
                if (!TweenCallbackRegistry.TryGet(evt.SubjectU64, remove: false, out var entry)) return;
                if (entry.Suppressed) return;
                state.Invoked++;
                try
                {
                    if (entry.Output is not { } output) throw new InvalidOperationException("Invalid tween output registration.");
                    output.Invoke(checked((byte)(evt.Flags & 0xFF)), new(evt.F320, evt.F321, evt.F322, evt.F323));
                }
                catch (Exception error) { state.Failed(entry.Owner, error); }
                return;
            }
            case EngineEventId.TweenCallback:
                DeliverCallback(evt.SubjectU64, release: false, releaseOnly: false, suppressedByReset: false, ref state);
                return;
            case EngineEventId.TweenRelease:
                DeliverCallback(evt.SubjectU64, release: true, releaseOnly: true, suppressedByReset: false, ref state);
                return;
            case EngineEventId.TweenObserver:
                DeliverCallback(
                    evt.SubjectU64,
                    release: true,
                    releaseOnly: false,
                    suppressedByReset: (EngineEventPhase)evt.Phase == EngineEventPhase.Cancel,
                    ref state);
                return;
        }
    }

    private static void DeliverCallback(ulong callbackId, bool release, bool releaseOnly, bool suppressedByReset, ref TweenDispatchState state)
    {
        if (!TweenCallbackRegistry.TryGet(callbackId, release, out var entry)) return;
        if (entry.Playback is { } playback)
        {
            try { playback.Deliver(entry.Suppressed || suppressedByReset, ref state, releaseOnly); }
            catch (Exception error) { state.Failed(entry.Owner, error); }
            return;
        }
        if (release) state.Released++;
        if (releaseOnly || entry.Suppressed || suppressedByReset) return;
        if (entry.Callback is { } callback) state.Invoke(entry.Owner, callback);
    }
}
