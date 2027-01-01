namespace Acacia.Engine.Audio;

public readonly record struct AudioPcmStreamOptions
{
    private readonly uint? _sampleRate;
    private readonly ushort? _channels;
    private readonly uint? _latencyMs;
    private readonly float? _volume;

    public AudioConcurrencyOptions? Concurrency { get; init; }
    public AudioAmbisonicOptions? Ambisonic { get; init; }

    public uint SampleRate
    {
        get => _sampleRate ?? 48_000;
        init => _sampleRate = AudioUnset.Store<uint>(value, 48_000);
    }
    public ushort Channels
    {
        get => _channels ?? 2;
        init => _channels = AudioUnset.Store<ushort>(value, 2);
    }

    /// <summary>Ring capacity in milliseconds; playback starts at quarter-full or Finish.</summary>
    public uint LatencyMs
    {
        get => _latencyMs ?? 120;
        init => _latencyMs = AudioUnset.Store<uint>(value, 120);
    }
    public AudioBusId Bus { get; init; }
    public float Volume
    {
        get => _volume ?? 1f;
        init => _volume = AudioUnset.Store(value, 1f);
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
        ulong frames = ((ulong)SampleRate * LatencyMs + 999) / 1000;
        AudioGuards.RequireParameter(
            SampleRate != 0 && Channels is >= 1 and <= 64 && LatencyMs != 0 && frames * Channels <= 1_048_576,
            "format",
            "nonzero rate/latency, 1..=64 channels, and at most 1048576 buffered samples required"
        );
        AudioGuards.RequireParameter(
            float.IsFinite(Volume) && Volume >= 0f,
            "volume",
            "must be finite and non-negative"
        );
        _ = AudioGuards.FadeMilliseconds(FadeIn, nameof(FadeIn));
        return new FfiAudioPcmStreamOptions
        {
            SampleRate = SampleRate,
            Channels = Channels,
            LatencyMs = LatencyMs,
            Bus = Bus.Value,
            Volume = Volume,
            Priority = Priority.Value,
            FadeInSeconds = FadeIn.Seconds,
            FadeShape = (byte)FadeIn.Shape,
        };
    }
}
