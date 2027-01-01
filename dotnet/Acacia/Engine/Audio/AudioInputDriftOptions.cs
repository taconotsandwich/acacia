namespace Acacia.Engine.Audio;

/// <summary>Smoothly adjusts monitor resampling to follow independent device clocks.</summary>
public readonly record struct AudioInputDriftOptions
{
    private readonly float? _maxCorrectionPpm;
    private readonly float? _responseSeconds;

    /// <summary>Maximum rate change in parts per million, from 1 to 10,000.</summary>
    public float MaxCorrectionPpm
    {
        get => _maxCorrectionPpm ?? 1000f;
        init => _maxCorrectionPpm = AudioUnset.Store(value, 1000f);
    }

    /// <summary>Response time in seconds, from 0.1 to 60. Longer values reject more jitter.</summary>
    public float ResponseSeconds
    {
        get => _responseSeconds ?? 2f;
        init => _responseSeconds = AudioUnset.Store(value, 2f);
    }
}
