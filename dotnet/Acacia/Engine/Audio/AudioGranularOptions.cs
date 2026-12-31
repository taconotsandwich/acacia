namespace Acacia.Engine.Audio;

/// <summary>
/// Bounded grain generator. Live changes affect future grains. Rate zero scrubs; negative rate scans backward
/// independently of grain pitch.
/// </summary>
public readonly record struct AudioGranularOptions
{
    public AudioGranularOptions() { }

    /// <summary>Preallocated pool size, 1..1024; fixed for this voice's lifetime.</summary>
    public ushort MaxGrains { get; init; } = 64;
    public float GrainsPerSecond { get; init; } = 20;
    public float GrainSeconds { get; init; } = 0.1f;
    public float DurationSpread { get; init; } = 0;
    public float PositionSpreadSeconds { get; init; } = 0;
    public float GrainPitch { get; init; } = 1;
    public float PitchSpreadSemitones { get; init; } = 0;
    public float Pan { get; init; } = 0;
    public float PanSpread { get; init; } = 0;
    public float Volume { get; init; } = 1;
    public float VolumeSpread { get; init; } = 0;
    public float Probability { get; init; } = 1;
    public float PlaybackRate { get; init; } = 1;
    public uint Seed { get; init; } = 0x9E3779B9;
    public AudioGrainEnvelope Envelope { get; init; } = AudioGrainEnvelope.Hann;
    public bool Looping { get; init; } = true;

    internal FfiAudioGranularOptions ToNative()
    {
        AudioGuards.RequireParameter(MaxGrains is >= 1 and <= 1024, "max_grains", "must be in 1..=1024");
        if (!EnumGuards.IsDefined(Envelope))
            throw new ArgumentOutOfRangeException(nameof(Envelope));
        Range(GrainsPerSecond, 0f, 1000f, "grains_per_second");
        Range(GrainSeconds, 0.001f, 10f, "grain_seconds");
        Range(DurationSpread, 0f, 1f, "duration_spread");
        Range(PositionSpreadSeconds, 0f, 600f, "position_spread_seconds");
        Range(GrainPitch, -4f, 4f, "grain_pitch");
        Range(PitchSpreadSemitones, 0f, 48f, "pitch_spread_semitones");
        Range(Pan, -1f, 1f, "pan");
        Range(PanSpread, 0f, 1f, "pan_spread");
        Range(Volume, 0f, 4f, "volume");
        Range(VolumeSpread, 0f, 4f, "volume_spread");
        Range(Probability, 0f, 1f, "probability");
        Range(PlaybackRate, -16f, 16f, "playback_rate");
        return new FfiAudioGranularOptions
        {
            GrainsPerSecond = GrainsPerSecond,
            GrainSeconds = GrainSeconds,
            DurationSpread = DurationSpread,
            PositionSpreadSeconds = PositionSpreadSeconds,
            GrainPitch = GrainPitch,
            PitchSpreadSemitones = PitchSpreadSemitones,
            Pan = Pan,
            PanSpread = PanSpread,
            Volume = Volume,
            VolumeSpread = VolumeSpread,
            Probability = Probability,
            PlaybackRate = PlaybackRate,
            Seed = Seed,
            MaxGrains = MaxGrains,
            Envelope = (byte)Envelope,
            Looping = (byte)(Looping ? 1 : 0),
        };
    }

    internal static AudioGranularOptions From(FfiAudioGranularOptions value) =>
        new()
        {
            GrainsPerSecond = value.GrainsPerSecond,
            GrainSeconds = value.GrainSeconds,
            DurationSpread = value.DurationSpread,
            PositionSpreadSeconds = value.PositionSpreadSeconds,
            GrainPitch = value.GrainPitch,
            PitchSpreadSemitones = value.PitchSpreadSemitones,
            Pan = value.Pan,
            PanSpread = value.PanSpread,
            Volume = value.Volume,
            VolumeSpread = value.VolumeSpread,
            Probability = value.Probability,
            PlaybackRate = value.PlaybackRate,
            Seed = value.Seed,
            MaxGrains = value.MaxGrains,
            Envelope = (AudioGrainEnvelope)value.Envelope,
            Looping = value.Looping != 0,
        };

    private static void Range(float value, float min, float max, string name) =>
        AudioGuards.RequireParameter(
            float.IsFinite(value) && value >= min && value <= max,
            name,
            "is outside the finite granular parameter range"
        );
}
