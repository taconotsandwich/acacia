using System.Globalization;
using System.Runtime.CompilerServices;

namespace Acacia.Testing;

public sealed record MeasureBudget
{
    public double? MaxMedianFrameMs { get; init; }
    public double? MaxP95FrameMs { get; init; }
    public ulong? MaxAllocationsPerFrame { get; init; }
    public ulong? MaxAllocatedBytesPerFrame { get; init; }

    /// <summary>
    /// Maximum allowed growth of the process peak RSS high-water mark across
    /// the measurement window, in bytes. Because this measures the process
    /// high-water mark, a window whose memory stays below an earlier peak
    /// reports 0.
    /// </summary>
    public ulong? MaxPeakRssGrowthBytes { get; init; }

    public ulong? MaxManagedAllocatedBytesPerFrame { get; init; }

    public void Check(Measurement measurement, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0)
    {
        ArgumentNullException.ThrowIfNull(measurement);
        Validate();
        int frames = measurement.SampleFrames;
        string name = measurement.Name;
        if (MaxMedianFrameMs is { } maxMedian && measurement.MedianFrameMs > maxMedian)
            ThrowDouble(name, "max_median_frame_ms", measurement.MedianFrameMs, maxMedian, "ms", frames, file, line);
        if (MaxP95FrameMs is { } maxP95 && measurement.P95FrameMs > maxP95)
            ThrowDouble(name, "max_p95_frame_ms", measurement.P95FrameMs, maxP95, "ms", frames, file, line);
        if (MaxAllocationsPerFrame is { } maxAllocs)
        {
            if (measurement.AllocationsPerFrame is not { } allocs)
                ThrowUnmeasured(
                    name,
                    "max_allocations_per_frame",
                    maxAllocs,
                    "allocations/frame",
                    frames,
                    "native allocations were not measured (no ProcessCountingAllocator installed)",
                    file,
                    line
                );
            else if (allocs > maxAllocs)
                ThrowUInt64(
                    name,
                    "max_allocations_per_frame",
                    allocs,
                    maxAllocs,
                    "allocations/frame",
                    frames,
                    file,
                    line
                );
        }
        if (MaxAllocatedBytesPerFrame is { } maxBytes)
        {
            if (measurement.AllocatedBytesPerFrame is not { } allocBytes)
                ThrowUnmeasured(
                    name,
                    "max_allocated_bytes_per_frame",
                    maxBytes,
                    "bytes/frame",
                    frames,
                    "native allocations were not measured (no ProcessCountingAllocator installed)",
                    file,
                    line
                );
            else if (allocBytes > maxBytes)
                ThrowUInt64(
                    name,
                    "max_allocated_bytes_per_frame",
                    allocBytes,
                    maxBytes,
                    "bytes/frame",
                    frames,
                    file,
                    line
                );
        }
        if (MaxPeakRssGrowthBytes is { } maxRss)
        {
            if (measurement.PeakRssGrowthBytes is not { } rssGrowth)
                ThrowUnmeasured(
                    name,
                    "max_peak_rss_growth_bytes",
                    maxRss,
                    "bytes",
                    frames,
                    "peak RSS growth was not measured on this platform",
                    file,
                    line
                );
            else if (rssGrowth > maxRss)
                ThrowUInt64(name, "max_peak_rss_growth_bytes", rssGrowth, maxRss, "bytes", frames, file, line);
        }
        if (MaxManagedAllocatedBytesPerFrame is { } maxManaged)
        {
            if (measurement.ManagedAllocatedBytesPerFrame is not { } managed)
                ThrowUnmeasured(
                    name,
                    "max_managed_allocated_bytes_per_frame",
                    maxManaged,
                    "bytes/frame",
                    frames,
                    "managed allocations were not measured",
                    file,
                    line
                );
            else if (managed > maxManaged)
                ThrowUInt64(
                    name,
                    "max_managed_allocated_bytes_per_frame",
                    managed,
                    maxManaged,
                    "bytes/frame",
                    frames,
                    file,
                    line
                );
        }
    }

    internal void Validate()
    {
        if (MaxMedianFrameMs is { } median && (!double.IsFinite(median) || median < 0))
            throw new ArgumentOutOfRangeException(
                nameof(MaxMedianFrameMs),
                median,
                "MaxMedianFrameMs must be finite and nonnegative."
            );
        if (MaxP95FrameMs is { } p95 && (!double.IsFinite(p95) || p95 < 0))
            throw new ArgumentOutOfRangeException(
                nameof(MaxP95FrameMs),
                p95,
                "MaxP95FrameMs must be finite and nonnegative."
            );
    }

    internal Dictionary<string, object?> ToCommandObject() =>
        new(StringComparer.Ordinal)
        {
            ["max_median_frame_ms"] = MaxMedianFrameMs,
            ["max_p95_frame_ms"] = MaxP95FrameMs,
            ["max_allocations_per_frame"] = MaxAllocationsPerFrame,
            ["max_allocated_bytes_per_frame"] = MaxAllocatedBytesPerFrame,
            ["max_peak_rss_growth_bytes"] = MaxPeakRssGrowthBytes,
            ["max_managed_allocated_bytes_per_frame"] = MaxManagedAllocatedBytesPerFrame,
        };

    private static void ThrowUnmeasured(
        string name,
        string metric,
        ulong limit,
        string unit,
        int frames,
        string reason,
        string file,
        int line
    )
    {
        string limitText = limit.ToString(CultureInfo.InvariantCulture);
        throw new TestFailure(
            $"measurement '{name}' cannot check {metric} (limit {limitText} {unit} over {frames} frames): {reason}",
            limitText,
            null,
            file,
            line
        );
    }

    private static void ThrowDouble(
        string name,
        string metric,
        double measured,
        double limit,
        string unit,
        int frames,
        string file,
        int line
    )
    {
        string measuredText = measured.ToString("F3", CultureInfo.InvariantCulture);
        string limitText = limit.ToString("F3", CultureInfo.InvariantCulture);
        throw new TestFailure(
            $"measurement '{name}' exceeded {metric}: measured {measuredText} {unit} > "
                + $"limit {limitText} {unit} over {frames} frames",
            limit.ToString(CultureInfo.InvariantCulture),
            measured.ToString(CultureInfo.InvariantCulture),
            file,
            line
        );
    }

    private static void ThrowUInt64(
        string name,
        string metric,
        ulong measured,
        ulong limit,
        string unit,
        int frames,
        string file,
        int line
    )
    {
        string measuredText = measured.ToString(CultureInfo.InvariantCulture);
        string limitText = limit.ToString(CultureInfo.InvariantCulture);
        throw new TestFailure(
            $"measurement '{name}' exceeded {metric}: measured {measuredText} {unit} > "
                + $"limit {limitText} {unit} over {frames} frames",
            limitText,
            measuredText,
            file,
            line
        );
    }
}
