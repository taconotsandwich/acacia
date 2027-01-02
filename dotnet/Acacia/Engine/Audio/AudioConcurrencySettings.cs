namespace Acacia.Engine.Audio;

public readonly record struct AudioConcurrencySettings
{
    private readonly int? _maxCount;

    public int MaxCount
    {
        get => _maxCount ?? 1;
        init => _maxCount = Unset.Store<int>(value, 1);
    }
    public AudioConcurrencyRule Rule { get; init; }
    public bool LimitToOwner { get; init; }
    public float RetriggerSeconds { get; init; }
    public AudioFade StealFade { get; init; }
    public AudioConcurrencyDucking Ducking { get; init; }

    internal FfiAudioConcurrencySettings ToNative()
    {
        AudioGuards.RequireParameter(
            MaxCount is >= 1 and <= 4096,
            "concurrency",
            "concurrency count must be between 1 and 4096"
        );
        if (!EnumGuards.IsDefined(Rule))
            throw new ArgumentOutOfRangeException(nameof(Rule));
        AudioGuards.RequireParameter(
            float.IsFinite(RetriggerSeconds) && RetriggerSeconds >= 0,
            "concurrency",
            "concurrency retrigger time must be finite and non-negative"
        );
        _ = AudioGuards.FadeMilliseconds(StealFade, nameof(StealFade));
        Ducking.Validate();
        return new FfiAudioConcurrencySettings
        {
            MaxCount = (uint)MaxCount,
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
            MaxCount = (int)value.MaxCount,
            Rule = (AudioConcurrencyRule)value.Rule,
            LimitToOwner = value.LimitToOwner != 0,
            RetriggerSeconds = value.RetriggerSeconds,
            StealFade = new AudioFade { Seconds = value.StealFadeSeconds, Shape = (CurveShape)value.StealFadeShape },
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
