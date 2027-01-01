namespace Acacia.Engine.Audio;

/// <summary>How to play the microphone back.</summary>
public readonly record struct AudioInputMonitorOptions
{
    private readonly float? _volume;
    private readonly uint? _latencyMs;
    private readonly bool _fixedRatio;
    private readonly AudioInputDriftOptions _drift;

    public AudioConcurrencyOptions? Concurrency { get; init; }

    /// <summary>The bus the voice plays on, with its effects and meters.</summary>
    public AudioBusId Bus { get; init; }
    public float Volume
    {
        get => _volume ?? 1f;
        init => _volume = AudioUnset.Store(value, 1f);
    }
    public AudioPriority Priority { get; init; }
    public AudioFade FadeIn { get; init; }

    /// <summary>
    /// Microphone audio queued before the voice starts; the voice plays that far behind the microphone.
    /// </summary>
    public uint LatencyMs
    {
        get => _latencyMs ?? 20;
        init => _latencyMs = AudioUnset.Store<uint>(value, 20);
    }

    /// <summary>
    /// Clock correction; null uses a fixed ratio. Buffering may grow to fit the output block and filter.
    /// </summary>
    public AudioInputDriftOptions? Drift
    {
        get => _fixedRatio ? null : _drift;
        init
        {
            _fixedRatio = value is null;
            _drift = value.GetValueOrDefault();
        }
    }
}
