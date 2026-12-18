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
    public byte Priority { get; init; } = 128;
    public AudioFade FadeIn { get; init; } = AudioFade.Immediate;

    internal FfiAudioPcmStreamOptions ToNative()
    {
        if (SampleRate == 0)
            throw new ArgumentOutOfRangeException(nameof(SampleRate));
        if (Channels is 0 or > 64)
            throw new ArgumentOutOfRangeException(nameof(Channels));
        if (Ambisonic is { } soundfield)
        {
            _ = soundfield.ToNative();
            if (Channels != 4)
                throw new ArgumentException("Ambisonic PCM requires four channels.", nameof(Channels));
        }
        if (LatencyMs == 0)
            throw new ArgumentOutOfRangeException(nameof(LatencyMs));
        ulong frames = ((ulong)SampleRate * LatencyMs + 999) / 1000;
        if (frames > 1_048_576ul / Channels)
            throw new ArgumentOutOfRangeException(
                nameof(LatencyMs),
                "PCM ring may hold at most 1048576 interleaved samples."
            );
        AudioGuards.RequireNonNegative(Volume, nameof(Volume));
        AudioGuards.RequireFade(FadeIn, nameof(FadeIn));
        return new FfiAudioPcmStreamOptions
        {
            SampleRate = SampleRate,
            Channels = Channels,
            LatencyMs = LatencyMs,
            Bus = Bus.Value,
            Volume = Volume,
            Priority = Priority,
            FadeInSeconds = FadeIn.Seconds,
            FadeShape = (byte)FadeIn.Shape,
        };
    }
}
