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
            TweenSequenceRunner.ResetForPlayExit();
        }
        finally
        {
            TweenBindingCache.ResetForPlayExit();
        }
    }

    /// <summary>
    /// Single per-frame entry point: drain completion delegates first so any
    /// finishing tween's callback runs before sequence polling, then advance
    /// every <see cref="TweenSequence"/> playback enrolled in
    /// <see cref="TweenSequenceRunner"/> by <paramref name="deltaSeconds"/>.
    /// Zero managed allocation when no completions are pending and no
    /// sequences are running.
    /// </summary>
    public static void Tick(float deltaSeconds)
    {
        TweenGuards.RequireDeltaTime(deltaSeconds, nameof(deltaSeconds));
        List<Exception>? failures = null;
        DrainCompletionsCore(ref failures);
        try { TweenSequenceRunner.Tick(deltaSeconds); }
        catch (Exception error) { (failures ??= new()).Add(error); }
        ThrowCallbackFailures(failures);
    }

    /// <summary>
    /// Drain pending completion delegates, invoke each <see cref="Action"/> on
    /// the calling thread, and remove them from the callback registry. Call
    /// once per frame after the engine's Update phase. Zero managed allocation
    /// when no completions are pending.
    /// </summary>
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
