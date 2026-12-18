namespace Acacia.Engine.Audio;

public readonly record struct AudioConcurrencySettings
{
    public uint MaxCount { get; init; } = 1;
    public AudioConcurrencyRule Rule { get; init; }
    public bool LimitToOwner { get; init; }
    public float RetriggerSeconds { get; init; }
    public AudioFade StealFade { get; init; }
    public AudioConcurrencyDucking Ducking { get; init; } = new();

    public AudioConcurrencySettings() { }

    internal FfiAudioConcurrencySettings ToNative()
    {
        if (MaxCount is 0 or > 4096)
            throw new ArgumentOutOfRangeException(nameof(MaxCount));
        if (!EnumGuards.IsDefined(Rule))
            throw new ArgumentOutOfRangeException(nameof(Rule));
        AudioGuards.RequireNonNegative(RetriggerSeconds, nameof(RetriggerSeconds));
        AudioGuards.RequireFade(StealFade, nameof(StealFade));
        Ducking.Validate();
        return new FfiAudioConcurrencySettings
        {
            MaxCount = MaxCount,
            Rule = (byte)Rule,
            LimitToOwner = LimitToOwner ? (byte)1 : (byte)0,
            RetriggerSeconds = RetriggerSeconds,
            StealFadeSeconds = StealFade.Seconds,
            StealFadeShape = (byte)StealFade.Shape,
            DuckVolumeScale = Ducking.VolumeScale,
            DuckAttackSeconds = Ducking.AttackSeconds,
            DuckRecoverySeconds = Ducking.RecoverySeconds,
            DuckMode = (byte)Ducking.Mode,
            DuckCanRecover = Ducking.CanRecover ? (byte)1 : (byte)0,
        };
    }

    internal static AudioConcurrencySettings FromNative(FfiAudioConcurrencySettings value) =>
        new()
        {
            MaxCount = value.MaxCount,
            Rule = (AudioConcurrencyRule)value.Rule,
            LimitToOwner = value.LimitToOwner != 0,
            RetriggerSeconds = value.RetriggerSeconds,
            StealFade = new AudioFade { Seconds = value.StealFadeSeconds, Shape = (FadeShape)value.StealFadeShape },
            Ducking = new AudioConcurrencyDucking
            {
                VolumeScale = value.DuckVolumeScale,
                AttackSeconds = value.DuckAttackSeconds,
                RecoverySeconds = value.DuckRecoverySeconds,
                Mode = (AudioDuckingMode)value.DuckMode,
                CanRecover = value.DuckCanRecover != 0,
            },
        };
}
