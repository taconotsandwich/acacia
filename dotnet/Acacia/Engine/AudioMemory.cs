namespace Acacia.Engine;

public enum AudioMemoryCategory : byte { Samples, Streams, Analysis, Recording, Dsp }

/// <summary>Admitted storage and preparation headroom, excluding allocator,
/// OS and plugin internals. This is not process memory usage.</summary>
public readonly record struct AudioMemoryUsage(ulong LimitBytes, ulong ReservedBytes, ulong PeakBytes, ulong RejectedAllocations)
{
    internal static AudioMemoryUsage FromNative(FfiAudioMemoryUsage value) =>
        new(value.LimitBytes, value.ReservedBytes, value.PeakBytes, value.RejectedAllocations);
}

public static class AudioMemory
{
    public static unsafe AudioSampleMemory Samples
    {
        get
        {
            FfiAudioSampleMemory value;
            AudioInterop.Check(NativeMethods.acacia_audio_sample_memory((IntPtr)(&value)), "Audio sample memory read failed");
            return AudioSampleMemory.FromNative(value);
        }
    }

    /// <summary>A null category selects the total across all engine categories.</summary>
    public static unsafe AudioMemoryUsage Usage(AudioMemoryCategory? category = null)
    {
        int nativeCategory = Category(category);
        FfiAudioMemoryUsage value;
        AudioInterop.Check(NativeMethods.acacia_audio_memory_usage(nativeCategory, (IntPtr)(&value)), "Audio memory read failed");
        return AudioMemoryUsage.FromNative(value);
    }

    /// <summary>Defaults to ulong.MaxValue. Lowering below retained storage
    /// fails without changing the limit or evicting banks.</summary>
    public static void SetLimit(ulong bytes, AudioMemoryCategory? category = null) =>
        AudioInterop.Check(NativeMethods.acacia_audio_set_memory_limit(Category(category), bytes), "Audio memory limit change failed");

    private static int Category(AudioMemoryCategory? category)
    {
        if (category is not { } value) return -1;
        EnumGuards.ThrowIfUndefined(value, nameof(category));
        return (int)value;
    }
}
