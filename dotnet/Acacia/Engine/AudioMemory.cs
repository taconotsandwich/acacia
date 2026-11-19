namespace Acacia.Engine;

public enum AudioMemoryCategory : byte { Samples, Streams, Analysis, Recording, Dsp }

/// <summary>Admitted storage and preparation headroom, excluding allocator,
/// OS and plugin internals. This is not process memory usage.</summary>
public readonly record struct AudioMemoryUsage(ulong LimitBytes, ulong ReservedBytes, ulong PeakBytes, ulong RejectedAllocations)
{
    internal static AudioMemoryUsage FromNative(FfiAudioMemoryUsage value) =>
        new(value.LimitBytes, value.ReservedBytes, value.PeakBytes, value.RejectedAllocations);
}

public sealed class AudioMemory : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    private AudioMemory(ulong handle) => _handle = handle;

    public static unsafe AudioMemory Create()
    {
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_memory_create((IntPtr)(&handle)), "Audio memory creation failed");
        return new(handle);
    }

    public static unsafe AudioMemory FromRuntime()
    {
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_memory_from_runtime((IntPtr)(&handle)), "Audio runtime memory is unavailable");
        return new(handle);
    }

    internal ulong RequireHandle()
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        return _handle;
    }

    public unsafe AudioSampleMemory Samples
    {
        get
        {
            FfiAudioSampleMemory value;
            AudioInterop.Check(NativeMethods.acacia_audio_sample_memory(RequireHandle(), (IntPtr)(&value)), "Audio sample memory read failed");
            return AudioSampleMemory.FromNative(value);
        }
    }

    /// <summary>A null category selects the total across all engine categories.</summary>
    public unsafe AudioMemoryUsage Usage(AudioMemoryCategory? category = null)
    {
        int nativeCategory = Category(category);
        FfiAudioMemoryUsage value;
        AudioInterop.Check(NativeMethods.acacia_audio_memory_usage(RequireHandle(), nativeCategory, (IntPtr)(&value)), "Audio memory read failed");
        return AudioMemoryUsage.FromNative(value);
    }

    /// <summary>Defaults to ulong.MaxValue. Lowering below retained storage
    /// fails without changing the limit or evicting banks.</summary>
    public void SetLimit(ulong bytes, AudioMemoryCategory? category = null) =>
        AudioInterop.Check(NativeMethods.acacia_audio_set_memory_limit(RequireHandle(), Category(category), bytes), "Audio memory limit change failed");

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_memory_release(_handle), "Audio memory release failed");
    }

    private static int Category(AudioMemoryCategory? category)
    {
        if (category is not { } value) return -1;
        EnumGuards.ThrowIfUndefined(value, nameof(category));
        return (int)value;
    }
}
