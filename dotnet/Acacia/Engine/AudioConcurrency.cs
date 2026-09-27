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

public readonly record struct AudioConcurrencySettings
{
    public uint MaxCount { get; init; } = 1;
    public AudioConcurrencyRule Rule { get; init; }
    public bool LimitToOwner { get; init; }
    public float RetriggerSeconds { get; init; }
    public AudioFade StealFade { get; init; }

    public AudioConcurrencySettings() { }

    internal FfiAudioConcurrencySettings ToNative()
    {
        if (MaxCount is 0 or > 4096) throw new ArgumentOutOfRangeException(nameof(MaxCount));
        if (!Enum.IsDefined(Rule)) throw new ArgumentOutOfRangeException(nameof(Rule));
        AudioGuards.RequireNonNegative(RetriggerSeconds, nameof(RetriggerSeconds));
        AudioGuards.RequireFade(StealFade, nameof(StealFade));
        return new FfiAudioConcurrencySettings
        {
            max_count = MaxCount,
            rule = (byte)Rule,
            limit_to_owner = LimitToOwner ? (byte)1 : (byte)0,
            retrigger_seconds = RetriggerSeconds,
            steal_fade_seconds = StealFade.Seconds,
            steal_fade_shape = (byte)StealFade.Shape,
        };
    }

    internal static AudioConcurrencySettings FromNative(FfiAudioConcurrencySettings value) => new()
    {
        MaxCount = value.max_count,
        Rule = (AudioConcurrencyRule)value.rule,
        LimitToOwner = value.limit_to_owner != 0,
        RetriggerSeconds = value.retrigger_seconds,
        StealFade = new AudioFade { Seconds = value.steal_fade_seconds, Shape = (FadeShape)value.steal_fade_shape },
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
