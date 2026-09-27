namespace Acacia.Engine;

public enum AudioConcurrencyRule : byte
{
    PreventNew,
    StopOldest,
    StopFarthestThenPreventNew,
    StopFarthestThenOldest,
    StopLowestPriority,
    StopQuietest,
    StopLowestPriorityThenPreventNew,
}

public enum AudioDuckingMode : byte { Age, Distance, Priority }

public readonly record struct AudioConcurrencyDucking
{
    public float VolumeScale { get; init; } = 1;
    public AudioDuckingMode Mode { get; init; }
    public float AttackSeconds { get; init; }
    public float RecoverySeconds { get; init; }
    public bool CanRecover { get; init; } = true;

    public AudioConcurrencyDucking() { }

    internal void Validate()
    {
        AudioGuards.RequireNonNegative(VolumeScale, nameof(VolumeScale));
        if (VolumeScale > 1) throw new ArgumentOutOfRangeException(nameof(VolumeScale));
        if (!Enum.IsDefined(Mode)) throw new ArgumentOutOfRangeException(nameof(Mode));
        AudioGuards.RequireNonNegative(AttackSeconds, nameof(AttackSeconds));
        AudioGuards.RequireNonNegative(RecoverySeconds, nameof(RecoverySeconds));
    }
}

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
        if (MaxCount is 0 or > 4096) throw new ArgumentOutOfRangeException(nameof(MaxCount));
        if (!Enum.IsDefined(Rule)) throw new ArgumentOutOfRangeException(nameof(Rule));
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

    internal static AudioConcurrencySettings FromNative(FfiAudioConcurrencySettings value) => new()
    {
        MaxCount = value.MaxCount,
        Rule = (AudioConcurrencyRule)value.Rule,
        LimitToOwner = value.LimitToOwner != 0,
        RetriggerSeconds = value.RetriggerSeconds,
        StealFade = new AudioFade { Seconds = value.StealFadeSeconds, Shape = (FadeShape)value.StealFadeShape },
        Ducking = new AudioConcurrencyDucking {
            VolumeScale = value.DuckVolumeScale,
            AttackSeconds = value.DuckAttackSeconds,
            RecoverySeconds = value.DuckRecoverySeconds,
            Mode = (AudioDuckingMode)value.DuckMode,
            CanRecover = value.DuckCanRecover != 0,
        },
    };
}

public static partial class Audio
{
    /// <summary>Configure a shared event limit. Active groups cannot be changed. At most 64 groups and 4,096 pending owner cooldowns are supported.</summary>
    public static unsafe void ConfigureConcurrency(string name, AudioConcurrencySettings settings)
    {
        byte[] bytes = ConcurrencyName(name);
        FfiAudioConcurrencySettings value = settings.ToNative();
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_configure_concurrency((IntPtr)data, bytes.Length, (IntPtr)(&value)), "Concurrency configuration failed");
    }

    public static unsafe AudioConcurrencySettings? GetConcurrency(string name)
    {
        byte[] bytes = ConcurrencyName(name);
        FfiAudioConcurrencySettings value;
        fixed (byte* data = bytes)
        {
            int result = NativeMethods.acacia_audio_get_concurrency((IntPtr)data, bytes.Length, (IntPtr)(&value));
            if (result < 0) throw new InvalidOperationException(NativeErrors.Describe("Concurrency read failed"));
            return result == 0 ? null : AudioConcurrencySettings.FromNative(value);
        }
    }

    public static unsafe void RemoveConcurrency(string name)
    {
        byte[] bytes = ConcurrencyName(name);
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_remove_concurrency((IntPtr)data, bytes.Length), "Concurrency removal failed");
    }

    private static byte[] ConcurrencyName(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        if (bytes.Length > 256) throw new ArgumentOutOfRangeException(nameof(name));
        return bytes;
    }
}
