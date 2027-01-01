namespace Acacia.Engine.Audio;

public readonly record struct AudioPcmStreamOptions
{
    public AudioConcurrencyOptions? Concurrency { get; init; }
    public AudioAmbisonicOptions? Ambisonic { get; init; }

    public AudioPcmStreamOptions() { }

    public uint SampleRate { get; init; } = 48_000;
    public ushort Channels { get; init; } = 2;

    /// <summary>Ring capacity in milliseconds; playback starts at quarter-full or Finish.</summary>
    public uint LatencyMs { get; init; } = 120;
    public AudioBusId Bus { get; init; } = AudioBusId.Master;
    public float Volume { get; init; } = 1f;
    public AudioPriority Priority { get; init; }
    public AudioFade FadeIn { get; init; } = AudioFade.Immediate;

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
