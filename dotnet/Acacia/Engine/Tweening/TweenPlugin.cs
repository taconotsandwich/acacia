namespace Acacia.Engine.Tweening;

/// <summary>
/// Lifecycle hooks for the tweening subsystem. The spec describes this as an
/// <c>IPlugin : Build</c>, but no such interface exists in C# today; for now
/// this is a plain static class with explicit <see cref="Initialize"/> and
/// <see cref="DrainCompletions"/> entry points.
/// </summary>
public static class TweenPlugin
{
    public const int DefaultCapacity = 4096;

    private const int DrainBatchSize = 64;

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
                TweenLease.Check(NativeMethods.acacia_tween_copy_snapshots((uint)written,
                    (IntPtr)pointer, requested, (IntPtr)(&count)));
            for (int i = 0; i < count; i++)
                destination[written + i] = TweenSnapshot.FromNative(buffer[i]);
            written += (int)count;
            if (count < requested) break;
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
            throw new ArgumentOutOfRangeException(nameof(capacity), capacity, "Capacity must be positive.");

        StatusCode status = NativeMethods.acacia_tween_init((uint)capacity);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("TweenPlugin.Initialize failed", status));

    }

    /// <summary>
    /// End the current session, releasing callbacks without invoking completion
    /// handlers. Capacity is retained and handles from the old session stay stale.
    /// </summary>
    public static void Reset()
    {
        ulong endingCallbacks = TweenCallbackRegistry.LastIssued;
        StatusCode status = NativeMethods.acacia_tween_reset();
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("TweenPlugin.Reset failed", status));

        TweenCallbackRegistry.SuppressThrough(endingCallbacks);
        try
        {
            DrainCompletions();
        }
        finally
        {
            TweenBindingCache.ResetForPlayExit();
        }
    }

    /// <summary>
    /// Dispatch native notifications. Engine phases advance all playback, including sequences.
    /// </summary>
    public static void Tick(float deltaSeconds)
    {
        TweenGuards.RequireDeltaTime(deltaSeconds, nameof(deltaSeconds));
        List<Exception>? failures = null;
        DrainCompletionsCore(ref failures);
        ThrowCallbackFailures(failures);
    }

    /// <summary>
    /// Advance Manual playback in phase order without dispatching user callbacks.
    /// </summary>
    public static void AdvanceManual(double deltaSeconds)
    {
        TweenSettings.RequireTime(deltaSeconds, nameof(deltaSeconds));
        TweenLease.Check(NativeMethods.acacia_tween_advance_manual(deltaSeconds));
    }

    /// <summary>Advance one domain and phase, then dispatch its callbacks.</summary>
    public static void Advance(double deltaSeconds, TweenClock clock = TweenClock.Manual, TweenUpdatePhase phase = TweenUpdatePhase.Update)
    {
        TweenSettings.RequireTime(deltaSeconds, nameof(deltaSeconds));
        EnumGuards.ThrowIfUndefined(clock, nameof(clock));
        EnumGuards.ThrowIfUndefined(phase, nameof(phase));
        TweenLease.Check(NativeMethods.acacia_tween_advance(deltaSeconds, (byte)clock, (byte)phase));
        DrainQueuedCompletions();
    }

    internal static void DrainQueuedCompletions()
    {
        List<Exception>? failures = null;
        DrainCompletionsCore(ref failures, false);
        ThrowCallbackFailures(failures);
    }

    public static void DrainCompletions()
    {
        List<Exception>? failures = null;
        DrainCompletionsCore(ref failures);
        ThrowCallbackFailures(failures);
    }

    private static unsafe void DrainCompletionsCore(ref List<Exception>? failures, bool dispatchNative = true)
    {
        if (dispatchNative && !CheckDrainStatus(NativeMethods.acacia_tween_dispatch(), ref failures)) return;
        // Snapshot the dispatch epoch. User callbacks may enqueue more work;
        // those notifications belong to the next dispatch.
        uint remaining = 0;
        StatusCode status = NativeMethods.acacia_tween_drain_completions(
            IntPtr.Zero, 0, (IntPtr)(&remaining));
        if (!CheckDrainStatus(status, ref failures)) return;

        Span<FfiTweenCompleted> buffer = stackalloc FfiTweenCompleted[DrainBatchSize];
        while (remaining != 0)
        {
            uint count = 0;
            uint requested = Math.Min(remaining, (uint)buffer.Length);
            fixed (FfiTweenCompleted* ptr = buffer)
            {
                status = NativeMethods.acacia_tween_drain_completions(
                    (IntPtr)ptr, requested, (IntPtr)(&count));
            }
            if (!CheckDrainStatus(status, ref failures)) return;
            if (count == 0) return;
            DispatchBatch(buffer[..checked((int)count)], ref failures);
            remaining -= count;
        }
    }

    internal static void DispatchBatch(
        ReadOnlySpan<FfiTweenCompleted> records, ref List<Exception>? failures)
    {
        foreach (var record in records)
        {
            Action? callback = record.Invoke == 2 ? TweenCallbackRegistry.Get(record.CallbackId)
                : TweenCallbackRegistry.Take(record.CallbackId, record.Invoke == 3);
            if (record.Invoke == 0) continue;
            try
            {
                if (record.Invoke is < 1 or > 4)
                    throw new InvalidOperationException("Invalid tween notification disposition.");
                callback?.Invoke();
            }
            catch (Exception error)
            {
                (failures ??= new()).Add(error);
            }
        }
    }

    private static bool CheckDrainStatus(StatusCode status, ref List<Exception>? failures)
    {
        if (status == StatusCode.Ok) return true;
        (failures ??= new()).Add(new InvalidOperationException(
            NativeErrors.Describe("TweenPlugin.DrainCompletions failed", status)));
        return false;
    }

    private static void ThrowCallbackFailures(List<Exception>? failures)
    {
        if (failures is { Count: > 0 })
            throw new AggregateException("Tween callback dispatch failed.", failures);
    }
}
