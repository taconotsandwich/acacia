namespace Acacia.Engine.Tweening;

/// <summary>
/// Initialization, manual advancement, callback dispatch, and session teardown.
/// </summary>
internal static class TweenPlugin
{
    public const int DefaultCapacity = 4096;

    private const int DrainBatchSize = 64;

    public static unsafe int CopyScheduledDiagnostics(Span<TweenAdvanceDiagnostic> destination)
    {
        Span<FfiTweenAdvanceDiagnostic> buffer = stackalloc FfiTweenAdvanceDiagnostic[8];
        uint count = 0;
        fixed (FfiTweenAdvanceDiagnostic* pointer = buffer)
            TweenLease.Check(
                NativeMethods.acacia_tween_copy_scheduled_diagnostics(
                    (IntPtr)pointer,
                    (uint)Math.Min(destination.Length, buffer.Length),
                    (IntPtr)(&count)
                )
            );
        for (int i = 0; i < count; i++)
        {
            ref readonly var value = ref buffer[i];
            TweenClock clock = value.Clock switch
            {
                0 => TweenClock.Game,
                1 => TweenClock.Real,
                _ => TweenClock.Manual,
            };
            destination[i] = new(
                clock,
                (TweenUpdatePhase)value.Phase,
                value.HasError == 0 ? null : (TweenError)value.LastError,
                value.ConsecutiveRejections,
                value.DiscardedTime
            );
        }
        return (int)count;
    }

    /// <summary>Copy active root snapshots into caller storage without allocating.</summary>
    public static unsafe int CopySnapshots(Span<TweenSnapshot> destination)
    {
        Span<FfiTweenSnapshot> buffer = stackalloc FfiTweenSnapshot[DrainBatchSize];
        int written = 0;
        while (written < destination.Length)
        {
            uint count = 0;
            uint requested = (uint)Math.Min(buffer.Length, destination.Length - written);
            fixed (FfiTweenSnapshot* pointer = buffer)
                TweenLease.Check(
                    NativeMethods.acacia_tween_copy_snapshots(
                        (uint)written,
                        (IntPtr)pointer,
                        requested,
                        (IntPtr)(&count)
                    )
                );
            for (int i = 0; i < count; i++)
                destination[written + i] = TweenSnapshot.FromNative(buffer[i]);
            written += (int)count;
            if (count < requested)
                break;
        }
        return written;
    }

    /// <summary>
    /// Initialize the tween resources on the Rust side. Must be called once
    /// before any <c>Tween.*</c> API is used. Safe to call multiple times;
    /// subsequent calls with the same capacity are no-ops on the native side.
    /// </summary>
    public static void Initialize(int capacity = DefaultCapacity)
    {
        if (capacity <= 0)
            throw TweenErrors.Create(TweenError.InvalidValue, nameof(capacity), capacity, "Capacity must be positive.");

        Initialize(TweenCapacity.ForRoots((uint)capacity));
    }

    public static unsafe void Initialize(TweenCapacity capacity)
    {
        FfiTweenCapacity native = new()
        {
            Tweens = capacity.Tweens,
            Sequences = capacity.Sequences,
            TimelineNodes = capacity.TimelineNodes,
            Callbacks = capacity.Callbacks,
            PendingNotifications = capacity.PendingNotifications,
        };
        TweenLease.Check(NativeMethods.acacia_tween_init_capacity((IntPtr)(&native)));
    }

    public static unsafe TweenStatistics GetStatistics()
    {
        FfiTweenStatistics native = default;
        TweenLease.Check(NativeMethods.acacia_tween_get_statistics((IntPtr)(&native)));
        return new(native.LiveTweens, native.LiveSequences, native.ReservedCallbacks, native.PendingNotifications);
    }

    /// <summary>
    /// End the current session, releasing callbacks without invoking completion
    /// handlers. Capacity is retained and handles from the old session stay stale.
    /// </summary>
    public static unsafe TweenDispatchReport Reset()
    {
        ulong endingCallbacks = TweenCallbackRegistry.LastIssued;
        byte started = 0;
        TweenLease.Check(NativeMethods.acacia_tween_reset_begin((IntPtr)(&started)));
        if (started == 0)
            return new(0, 0, Array.Empty<TweenCallbackFailure>());
        try
        {
            TweenCallbackRegistry.SuppressThrough(endingCallbacks);
            var state = TweenDispatch.Run(reset: true);
            TweenCallbackRegistry.ReleaseThrough(endingCallbacks, ref state);
            return state.Report;
        }
        finally
        {
            TweenBindingCache.ResetForPlayExit();
            TweenLease.Check(NativeMethods.acacia_tween_reset_end());
        }
    }

    /// <summary>
    /// Dispatch native notifications. Engine phases advance all playback, including sequences.
    /// </summary>
    public static void Tick(float deltaSeconds)
    {
        TweenGuards.RequireDeltaTime(deltaSeconds, nameof(deltaSeconds));
        TweenDispatch.Run().ThrowFailures();
    }

    /// <summary>
    /// Advance Manual playback in phase order without dispatching user callbacks.
    /// </summary>
    public static void AdvanceManual(double deltaSeconds)
    {
        TweenSettings.RequireTime(deltaSeconds, nameof(deltaSeconds));
        TweenLease.Check(NativeMethods.acacia_tween_advance_manual(deltaSeconds));
    }

    /// <summary>Advance manual playback and dispatch its callbacks.</summary>
    public static void Advance(double deltaSeconds, TweenUpdatePhase phase = TweenUpdatePhase.Update) =>
        Advance(deltaSeconds, TweenClock.Manual, phase);

    /// <summary>Advance one domain and phase, then dispatch its callbacks.</summary>
    public static unsafe void Advance(
        double deltaSeconds,
        TweenClock clock,
        TweenUpdatePhase phase = TweenUpdatePhase.Update
    )
    {
        TweenSettings.RequireTime(deltaSeconds, nameof(deltaSeconds));
        clock.Validate(nameof(clock));
        TweenErrors.RequireEnum(phase, nameof(phase));
        StatusCode status;
        if (clock.NativeKind < 3)
        {
            status = NativeMethods.acacia_tween_advance(deltaSeconds, clock.NativeKind, (byte)phase);
        }
        else
        {
            byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(clock.ClockId?.ToString()!, nameof(clock));
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.acacia_tween_advance_clock(deltaSeconds, (IntPtr)ptr, bytes.Length, (byte)phase);
            }
        }
        var error = TweenLease.CaptureError(status);
        TweenDispatchState dispatch;
        try
        {
            dispatch = TweenDispatch.Run();
        }
        catch (Exception dispatchError) when (error is not null)
        {
            throw new AggregateException("Tween advancement and callback dispatch failed.", error, dispatchError);
        }
        dispatch.ThrowFailures(error);
    }

    public static TweenDispatchReport DrainCallbacks() => TweenDispatch.Run().Report;

    public static void DrainCompletions() => TweenDispatch.Run().ThrowFailures();

    internal static void DispatchBatch(ReadOnlySpan<FfiEngineEvent> records, ref List<Exception>? failures)
    {
        TweenDispatchState state = new() { Exceptions = failures };
        TweenDispatch.Batch(records, ref state);
        failures = state.Exceptions;
    }
}
