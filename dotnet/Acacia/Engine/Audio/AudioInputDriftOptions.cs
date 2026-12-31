namespace Acacia.Engine.Audio;

/// <summary>Smoothly adjusts monitor resampling to follow independent device clocks.</summary>
public readonly record struct AudioInputDriftOptions
{
    public AudioInputDriftOptions() { }

    /// <summary>Maximum rate change in parts per million, from 1 to 10,000.</summary>
    public float MaxCorrectionPpm { get; init; } = 1000f;

    /// <summary>Response time in seconds, from 0.1 to 60. Longer values reject more jitter.</summary>
    public float ResponseSeconds { get; init; } = 2f;
}
