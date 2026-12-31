namespace Acacia.Testing;

public sealed record Measurement
{
    public string Name { get; init; } = "";
    public int SampleFrames { get; init; }
    public double MedianFrameMs { get; init; }
    public double P95FrameMs { get; init; }
    public double MinFrameMs { get; init; }
    public double MaxFrameMs { get; init; }
    public ulong? AllocationsPerFrame { get; init; }
    public ulong? AllocatedBytesPerFrame { get; init; }

    /// <summary>
    /// Growth of the process peak RSS high-water mark across the measurement
    /// window, in bytes. A window whose memory stays below an earlier peak
    /// reports 0; null when peak RSS is unavailable on the current platform.
    /// </summary>
    public ulong? PeakRssGrowthBytes { get; init; }

    public ulong? ManagedAllocatedBytesPerFrame { get; init; }
}
