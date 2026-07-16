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

        TweenCallbackRegistry.ResetForPlayExit();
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
        DrainCompletions();
        TweenSequenceRunner.Tick(deltaSeconds);
    }

    /// <summary>
    /// Drain pending completion delegates, invoke each <see cref="Action"/> on
    /// the calling thread, and remove them from the callback registry. Call
    /// once per frame after the engine's Update phase. Zero managed allocation
    /// when no completions are pending.
    /// </summary>
    public static void DrainCompletions()
    {
        unsafe
        {
            Span<FfiTweenCompleted> buffer = stackalloc FfiTweenCompleted[DrainBatchSize];
            while (true)
            {
                uint count = 0;
                fixed (FfiTweenCompleted* ptr = buffer)
                {
                    StatusCode status = NativeMethods.acacia_tween_drain_completions(
                        (IntPtr)ptr,
                        (uint)buffer.Length,
                        (IntPtr)(&count));
                    if (status != StatusCode.Ok)
                        throw new InvalidOperationException(
                            NativeErrors.Describe("TweenPlugin.DrainCompletions failed", status));
                }

                int written = (int)count;
                for (int i = 0; i < written; i++)
                {
                    Action? callback = TweenCallbackRegistry.Take(buffer[i].CallbackId);
                    callback?.Invoke();
                }

                if (written < buffer.Length)
                    return;
            }
        }
    }
}
