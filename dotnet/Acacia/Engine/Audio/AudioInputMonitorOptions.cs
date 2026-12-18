namespace Acacia.Engine.Audio;

/// <summary>How to play the microphone back.</summary>
public readonly record struct AudioInputMonitorOptions
{
    public AudioConcurrencyOptions? Concurrency { get; init; }

    public AudioInputMonitorOptions() { }

    /// <summary>The bus the voice plays on, with its effects and meters.</summary>
    public AudioBusId Bus { get; init; } = AudioBusId.Master;
    public float Volume { get; init; } = 1f;
    public byte Priority { get; init; } = 128;
    public AudioFade FadeIn { get; init; } = AudioFade.Immediate;

    /// <summary>
    /// Microphone audio queued before the voice starts; the voice plays that far behind the microphone.
    /// </summary>
    public uint LatencyMs { get; init; } = 20;

    /// <summary>
    /// Clock correction; null uses a fixed ratio. Buffering may grow to fit the output block and filter.
    /// </summary>
    internal AudioInputDriftOptions? Drift { get; init; } = new AudioInputDriftOptions();
}
