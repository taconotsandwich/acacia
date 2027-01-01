namespace Acacia.Engine.Audio;

/// <summary>
/// Bounded grain generator. Live changes affect future grains. Rate zero scrubs; negative rate scans backward
/// independently of grain pitch.
/// </summary>
public readonly record struct AudioGranularOptions
{
    private readonly ushort? _maxGrains;
    private readonly float? _grainsPerSecond;
    private readonly float? _grainSeconds;
    private readonly float? _grainPitch;
    private readonly float? _volume;
    private readonly float? _probability;
    private readonly float? _playbackRate;
    private readonly uint? _seed;
    private readonly bool _notLooping;

    /// <summary>Preallocated pool size, 1..1024; fixed for this voice's lifetime.</summary>
    public ushort MaxGrains
    {
        get => _maxGrains ?? 64;
        init => _maxGrains = AudioUnset.Store<ushort>(value, 64);
    }
    public float GrainsPerSecond
    {
        get => _grainsPerSecond ?? 20;
        init => _grainsPerSecond = AudioUnset.Store(value, 20);
    }
    public float GrainSeconds
    {
        get => _grainSeconds ?? 0.1f;
        init => _grainSeconds = AudioUnset.Store(value, 0.1f);
    }
    public float DurationSpread { get; init; }
    public float PositionSpreadSeconds { get; init; }
    public float GrainPitch
    {
        get => _grainPitch ?? 1;
        init => _grainPitch = AudioUnset.Store(value, 1);
    }
    public float PitchSpreadSemitones { get; init; }
    public float Pan { get; init; }
    public float PanSpread { get; init; }
    public float Volume
    {
        get => _volume ?? 1;
        init => _volume = AudioUnset.Store(value, 1);
    }
    public float VolumeSpread { get; init; }
    public float Probability
    {
        get => _probability ?? 1;
        init => _probability = AudioUnset.Store(value, 1);
    }
    public float PlaybackRate
    {
        get => _playbackRate ?? 1;
        init => _playbackRate = AudioUnset.Store(value, 1);
    }
    public uint Seed
    {
        get => _seed ?? 0x9E3779B9;
        init => _seed = AudioUnset.Store<uint>(value, 0x9E3779B9);
    }
    public AudioGrainEnvelope Envelope { get; init; }
    public bool Looping
    {
        get => !_notLooping;
        init => _notLooping = !value;
    }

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
