using System.Diagnostics;

namespace Acacia.Engine;

internal enum FfiCallMode
{
    Direct = 0,
    SnapshotRead = 1,
    CommandWrite = 2,
    Query = 3,
    EventBuffer = 4,
    AuthoringOnly = 5,
}

internal readonly record struct FfiCallMetric(
    string Group,
    FfiCallMode Mode,
    string Name,
    ulong Count,
    TimeSpan TotalTime,
    TimeSpan MaxTime);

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

internal static class FfiCallProfiler
{
    private sealed class Counter
    {
        internal Counter(string group, FfiCallMode mode, string name)
        {
            Group = group;
            Mode = mode;
            Name = name;
        }

        internal string Group { get; }
        internal FfiCallMode Mode { get; }
        internal string Name { get; }
        internal ulong Count;
        internal long TotalTicks;
        internal long MaxTicks;
    }

    private static readonly object Gate = new();
    private static readonly Dictionary<string, Counter> Counters = new(StringComparer.Ordinal);
    private static volatile bool s_enabled;

    internal static bool Enabled => s_enabled;

    internal static void SetEnabled(bool enabled)
    {
        s_enabled = enabled;
    }

    internal static long GetTimestamp() => Stopwatch.GetTimestamp();

    internal static void Record(string group, FfiCallMode mode, string name, long startTimestamp)
    {
        if (!s_enabled)
            return;

        long elapsed = Stopwatch.GetTimestamp() - startTimestamp;
        if (elapsed < 0)
            elapsed = 0;

        lock (Gate)
        {
            if (!Counters.TryGetValue(name, out var counter))
            {
                counter = new Counter(group, mode, name);
                Counters.Add(name, counter);
            }

            counter.Count++;
            counter.TotalTicks += elapsed;
            if (elapsed > counter.MaxTicks)
                counter.MaxTicks = elapsed;
        }
    }

    internal static void Reset()
    {
        lock (Gate)
        {
            Counters.Clear();
        }
    }

    internal static IReadOnlyList<FfiCallMetric> Capture(bool reset = false)
    {
        lock (Gate)
        {
            var metrics = Counters
                .Values
                .Select(counter => new FfiCallMetric(
                    counter.Group,
                    counter.Mode,
                    counter.Name,
                    counter.Count,
                    ToTimeSpan(counter.TotalTicks),
                    ToTimeSpan(counter.MaxTicks)))
                .OrderByDescending(metric => metric.TotalTime)
                .ThenBy(metric => metric.Name, StringComparer.Ordinal)
                .ToArray();

            if (reset)
                Counters.Clear();

            return metrics;
        }
    }

    private static TimeSpan ToTimeSpan(long timestampTicks)
    {
        if (timestampTicks <= 0)
            return TimeSpan.Zero;

        return TimeSpan.FromSeconds((double)timestampTicks / Stopwatch.Frequency);
    }
}

/// <summary>
/// RAII-style profiling scope that calls <see cref="Profiler.EndScope"/> on
/// dispose. Use with a <c>using</c> statement for automatic scope management:
/// <code>
/// using var scope = Profiler.Scope("MyMethod");
/// // ... code to measure ...
/// </code>
/// </summary>
public readonly struct ProfilerScope : IDisposable
{
    private readonly bool _active;

    /// <summary>
    /// Begin a new profiling scope with the given name.
    /// </summary>
    /// <param name="name">Name of the scope shown in the profiler UI.</param>
    public ProfilerScope(string name)
    {
        Profiler.BeginScope(name);
        _active = true;
    }

    /// <summary>
    /// End the profiling scope.
    /// </summary>
    public void Dispose()
    {
        if (_active)
            Profiler.EndScope();
    }
}
