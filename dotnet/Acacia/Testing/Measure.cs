using System.Diagnostics;
using System.Runtime.CompilerServices;

namespace Acacia.Testing;

public static class Measure
{
    public static async Task Frames(
        TestContext context,
        string name,
        MeasureOptions? options = null,
        MeasureBudget? budget = null,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
    {
        ArgumentNullException.ThrowIfNull(context);
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Measurement name must be nonempty.", nameof(name));
        MeasureOptions resolved = options ?? new MeasureOptions();
        resolved.Validate();
        budget?.Validate();

        Dictionary<string, object?>? source = string.IsNullOrEmpty(file)
            ? null
            : new Dictionary<string, object?>(StringComparer.Ordinal) { ["file"] = file, ["line"] = (uint)line };
        context.Enqueue(
            TestCommandJson.Create(
                "begin_measure",
                ("name", name),
                ("options", resolved.ToCommandObject()),
                ("budget", budget?.ToCommandObject()),
                ("source", source)
            )
        );
        if (resolved.WarmupFrames > 0)
            await context.Wait.Frames(resolved.WarmupFrames);

        long startManaged = GC.GetAllocatedBytesForCurrentThread();
        await context.Wait.Frames(resolved.SampleFrames);
        long endManaged = GC.GetAllocatedBytesForCurrentThread();
        ulong managedDelta = endManaged > startManaged ? (ulong)(endManaged - startManaged) : 0UL;

        context.Enqueue(
            TestCommandJson.Create("end_measure", ("name", name), ("managed_allocated_bytes", managedDelta))
        );
    }

    public static Measurement Run(string name, int iterations, Action body)
    {
        ArgumentNullException.ThrowIfNull(body);
        return RunWithProbes(
            name,
            iterations,
            body,
            () =>
            {
                long start = Stopwatch.GetTimestamp();
                return () => Stopwatch.GetElapsedTime(start).TotalMilliseconds;
            },
            GC.GetAllocatedBytesForCurrentThread,
            ReadPeakRssBytes
        );
    }

    internal static Measurement RunWithProbes(
        string name,
        int iterations,
        Action body,
        Func<Func<double>> startTimer,
        Func<long> readManagedBytes,
        Func<ulong?> readPeakRss
    )
    {
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Measurement name must be nonempty.", nameof(name));
        if (iterations < 1)
            throw new ArgumentOutOfRangeException(
                nameof(iterations),
                iterations,
                "Measurement iterations must be greater than zero."
            );
        ulong? startPeakRss = readPeakRss();
        var durations = new double[iterations];
        ulong managedTotal = 0;
        for (int index = 0; index < iterations; index++)
        {
            long managedBefore = readManagedBytes();
            Func<double> stop = startTimer();
            body();
            double elapsedMs = stop();
            long managedAfter = readManagedBytes();
            durations[index] = double.IsFinite(elapsedMs) && elapsedMs >= 0 ? elapsedMs : 0.0;
            if (managedAfter > managedBefore)
                managedTotal += (ulong)(managedAfter - managedBefore);
        }
        ulong? endPeakRss = readPeakRss();
        ulong? peakRssGrowth =
            startPeakRss is { } startRss && endPeakRss is { } endRss
                ? (endRss > startRss ? endRss - startRss : 0UL)
                : null;
        Array.Sort(durations);
        double min = durations[0];
        double max = durations[^1];
        double median =
            iterations % 2 == 1
                ? durations[iterations / 2]
                : (durations[(iterations / 2) - 1] + durations[iterations / 2]) / 2.0;
        int p95Index = Math.Clamp((int)Math.Ceiling(0.95 * iterations) - 1, 0, iterations - 1);
        double p95 = durations[p95Index];
        ulong divisor = (ulong)iterations;
        return new Measurement
        {
            Name = name,
            SampleFrames = iterations,
            MedianFrameMs = median,
            P95FrameMs = p95,
            MinFrameMs = min,
            MaxFrameMs = max,
            AllocationsPerFrame = null,
            AllocatedBytesPerFrame = null,
            PeakRssGrowthBytes = peakRssGrowth,
            ManagedAllocatedBytesPerFrame = DivCeil(managedTotal, divisor),
        };
    }

    private static ulong DivCeil(ulong total, ulong divisor) => total == 0 ? 0UL : ((total - 1UL) / divisor) + 1UL;

    private static ulong? ReadPeakRssBytes()
    {
        try
        {
            using var process = Process.GetCurrentProcess();
            long peak = process.PeakWorkingSet64;
            if (peak <= 0)
                peak = process.WorkingSet64;
            if (peak > 0)
                return (ulong)peak;
        }
        catch (PlatformNotSupportedException) { }
        long workingSet = Environment.WorkingSet;
        return workingSet > 0 ? (ulong)workingSet : null;
    }
}
