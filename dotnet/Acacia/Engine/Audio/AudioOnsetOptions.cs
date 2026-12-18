using Acacia.Engine.Window;

namespace Acacia.Engine.Audio;

public readonly record struct AudioOnsetOptions
{
    public AudioOnsetOptions() { }

    public int WindowSize { get; init; } = 1024;
    public int HopSize { get; init; } = 256;

    /// <summary>Threshold is preceding flux mean plus this many standard deviations.</summary>
    public float Sensitivity { get; init; } = 1.5f;
    public float HistoryMs { get; init; } = 200f;
    public float MinIntervalMs { get; init; } = 50f;
    public float SilenceDb { get; init; } = -60f;
    public int EventCapacity { get; init; } = 64;
}
