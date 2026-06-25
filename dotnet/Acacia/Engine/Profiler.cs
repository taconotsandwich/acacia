using System.Diagnostics;

namespace Acacia.Engine;

public enum FfiCallMode
{
    Direct = 0,
    SnapshotRead = 1,
    CommandWrite = 2,
    Query = 3,
    EventBuffer = 4,
    AuthoringOnly = 5,
}

public readonly record struct FfiCallMetric(
    string Group,
    FfiCallMode Mode,
    string Name,
    ulong Count,
    TimeSpan TotalTime,
    TimeSpan MaxTime);

/// <summary>
/// Provides profiling utilities for measuring performance of gameplay code.
/// Use <see cref="ProfilerScope"/> for automatic scope management via
/// <c>using</c> blocks.
/// </summary>
public static class Profiler
{
    /// <summary>
    /// Enables managed FFI call metrics. Leave disabled outside diagnostics runs
    /// because timing every native boundary has measurable overhead.
    /// </summary>
    public static bool FfiMetricsEnabled
    {
        get => FfiCallProfiler.Enabled;
        set => FfiCallProfiler.SetEnabled(value);
    }

    /// <summary>Remove all accumulated FFI call metrics.</summary>
    public static void ResetFfiMetrics() => FfiCallProfiler.Reset();

    /// <summary>Read accumulated FFI call metrics. Pass <c>true</c> to reset after capture.</summary>
    public static IReadOnlyList<FfiCallMetric> CaptureFfiMetrics(bool reset = false) =>
        FfiCallProfiler.Capture(reset);

    /// <summary>
    /// Begin a named profiling scope. Must be paired with a call to
    /// <see cref="EndScope"/>. Prefer <see cref="ProfilerScope"/> for
    /// automatic pairing.
    /// </summary>
    /// <param name="name">Name of the scope shown in the profiler UI.</param>
    public static unsafe void BeginScope(string name)
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        fixed (byte* ptr = bytes)
        {
            var status = NativeMethods.acacia_profiler_begin_scope((IntPtr)ptr, (uint)bytes.Length);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Profiler begin scope failed", status));
        }
    }

    /// <summary>
    /// End the most recent profiling scope on this thread.
    /// </summary>
    public static void EndScope()
    {
        var status = NativeMethods.acacia_profiler_end_scope();
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Profiler end scope failed", status));
    }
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

    internal static IReadOnlyList<FfiCallMetric> Capture(bool reset)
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
/// using var scope = new ProfilerScope("MyMethod");
/// // ... code to measure ...
/// </code>
/// </summary>
public struct ProfilerScope : IDisposable
{
    /// <summary>
    /// Begin a new profiling scope with the given name.
    /// </summary>
    /// <param name="name">Name of the scope shown in the profiler UI.</param>
    public ProfilerScope(string name)
    {
        Profiler.BeginScope(name);
    }

    /// <summary>
    /// End the profiling scope.
    /// </summary>
    public void Dispose()
    {
        Profiler.EndScope();
    }
}
