namespace Acacia.Engine.Audio;

public readonly record struct AudioPcmStreamOptions
{
    private readonly int? _sampleRate;
    private readonly int? _channels;
    private readonly int? _latencyMs;
    private readonly float? _volume;

    public AudioConcurrencyOptions? Concurrency { get; init; }
    public AudioAmbisonicOptions? Ambisonic { get; init; }

    public int SampleRate
    {
        get => _sampleRate ?? 48_000;
        init => _sampleRate = Unset.Store<int>(value, 48_000);
    }
    public int Channels
    {
        get => _channels ?? 2;
        init => _channels = Unset.Store<int>(value, 2);
    }

    /// <summary>Ring capacity in milliseconds; playback starts at quarter-full or Finish.</summary>
    public int LatencyMs
    {
        get => _latencyMs ?? 120;
        init => _latencyMs = Unset.Store<int>(value, 120);
    }
    public AudioBusId Bus { get; init; }
    public float Volume
    {
        get => _volume ?? 1f;
        init => _volume = Unset.Store(value, 1f);
    }
    public AudioPriority Priority { get; init; }
    public AudioFade FadeIn { get; init; }

    internal FfiAudioPcmStreamOptions ToNative()
    {
        if (Ambisonic is { } soundfield)
        {
            _ = soundfield.ToNative();
            AudioGuards.RequireParameter(Channels == 4, "ambisonic stream", "requires four source channels");
        }
        Int128 frames = ((Int128)SampleRate * LatencyMs + 999) / 1000;
        AudioGuards.RequireParameter(
            SampleRate > 0 && Channels is >= 1 and <= 64 && LatencyMs > 0 && frames * Channels <= 1_048_576,
            "format",
            "positive rate/latency, 1..=64 channels, and at most 1048576 buffered samples required"
        );
        AudioGuards.RequireParameter(
            float.IsFinite(Volume) && Volume >= 0f,
            "volume",
            "must be finite and non-negative"
        );
        _ = AudioGuards.FadeMilliseconds(FadeIn, nameof(FadeIn));
        return new FfiAudioPcmStreamOptions
        {
            SampleRate = (uint)SampleRate,
            Channels = (ushort)Channels,
            LatencyMs = (uint)LatencyMs,
            Bus = Bus.Value,
            Volume = Volume,
            Priority = Priority.Value,
            FadeInSeconds = FadeIn.Seconds,
            FadeShape = (byte)FadeIn.Shape,
        };
    }
}
