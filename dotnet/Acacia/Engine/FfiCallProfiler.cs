using System.Diagnostics;

namespace Acacia.Engine;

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
