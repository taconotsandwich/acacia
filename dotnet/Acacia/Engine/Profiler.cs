namespace Acacia.Engine;

/// <summary>
/// Provides profiling utilities for measuring performance of gameplay code.
/// Use <see cref="Scope"/> or <see cref="ProfilerScope"/> for automatic scope
/// management via <c>using</c> blocks.
/// </summary>
public static class Profiler
{
    private interface IUtf8NativeCall
    {
        StatusCode Invoke(IntPtr ptr, uint len);
    }

    private readonly struct BeginScopeCall : IUtf8NativeCall
    {
        public StatusCode Invoke(IntPtr ptr, uint len) =>
            NativeMethods.acacia_profiler_begin_scope(ptr, len);
    }

    private readonly struct CounterCall(long delta) : IUtf8NativeCall
    {
        public StatusCode Invoke(IntPtr ptr, uint len) =>
            NativeMethods.acacia_profiler_counter(ptr, len, delta);
    }

    private readonly struct GaugeCall(double value) : IUtf8NativeCall
    {
        public StatusCode Invoke(IntPtr ptr, uint len) =>
            NativeMethods.acacia_profiler_gauge(ptr, len, value);
    }

    private static unsafe void InvokeWithUtf8Name<TCall>(string name, string errorPrefix, TCall call)
        where TCall : struct, IUtf8NativeCall
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        var utf8 = RuntimeReferenceGuards.StrictUtf8;
        int byteCount = utf8.GetByteCount(name);
        StatusCode status;
        if (byteCount <= 256)
        {
            Span<byte> stack = stackalloc byte[byteCount];
            int written = utf8.GetBytes(name.AsSpan(), stack);
            fixed (byte* ptr = stack)
            {
                status = call.Invoke((IntPtr)ptr, (uint)written);
            }
        }
        else
        {
            byte[] rented = utf8.GetBytes(name);
            fixed (byte* ptr = rented)
            {
                status = call.Invoke((IntPtr)ptr, (uint)rented.Length);
            }
        }

        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(errorPrefix, status));
    }

    /// <summary>
    /// Begin a named profiling scope. Must be paired with a call to
    /// <see cref="EndScope"/>. Prefer <see cref="Scope"/> or
    /// <see cref="ProfilerScope"/> for automatic pairing.
    /// </summary>
    /// <param name="name">Name of the scope shown in the profiler UI.</param>
    public static void BeginScope(string name) =>
        InvokeWithUtf8Name(name, "Profiler begin scope failed", new BeginScopeCall());

    /// <summary>
    /// End the most recent profiling scope on this thread.
    /// </summary>
    public static void EndScope()
    {
        var status = NativeMethods.acacia_profiler_end_scope();
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Profiler end scope failed", status));
    }

    /// <summary>
    /// Add a signed delta to a named profiling counter for the current frame.
    /// </summary>
    /// <param name="name">Counter name shown in the profiler UI.</param>
    /// <param name="delta">Signed delta summed across calls in the frame.</param>
    public static void Counter(string name, long delta) =>
        InvokeWithUtf8Name(name, "Profiler counter failed", new CounterCall(delta));

    /// <summary>
    /// Set a named profiling gauge to a finite floating-point sample for the current frame.
    /// </summary>
    /// <param name="name">Gauge name shown in the profiler UI.</param>
    /// <param name="value">Sample value (non-finite values are ignored).</param>
    public static void Gauge(string name, double value) =>
        InvokeWithUtf8Name(name, "Profiler gauge failed", new GaugeCall(value));

    /// <summary>
    /// Open a named profiling scope that ends when disposed.
    /// </summary>
    /// <param name="name">Name of the scope shown in the profiler UI.</param>
    public static ProfilerScope Scope(string name) => new(name);
}
