namespace Acacia.Engine.Audio;

/// <summary>The audio allocation budget: what each category holds and may hold.</summary>
public sealed class AudioMemory : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    private AudioMemory(ulong handle) => _handle = handle;

    internal static unsafe AudioMemory Create()
    {
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_memory_create((IntPtr)(&handle)), "Audio memory creation failed");
        return new(handle);
    }

    /// <summary>A handle on the running engine's budget; disposing it leaves the budget in place.</summary>
    public static unsafe AudioMemory FromRuntime()
    {
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_memory_from_runtime((IntPtr)(&handle)),
            "Audio runtime memory is unavailable"
        );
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
            AudioInterop.Check(
                NativeMethods.acacia_audio_sample_memory(RequireHandle(), (IntPtr)(&value)),
                "Audio sample memory read failed"
            );
            return AudioSampleMemory.FromNative(value);
        }
    }

    /// <summary>A null category selects the total across all engine categories.</summary>
    public unsafe AudioMemoryUsage Usage(AudioMemoryCategory? category = null)
    {
        int nativeCategory = Category(category);
        FfiAudioMemoryUsage value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_memory_usage(RequireHandle(), nativeCategory, (IntPtr)(&value)),
            "Audio memory read failed"
        );
        return AudioMemoryUsage.FromNative(value);
    }

    /// <summary>Unlimited until set. Lowering below retained storage
    /// fails without changing the limit or evicting banks.</summary>
    public void SetLimit(long bytes, AudioMemoryCategory? category = null)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(bytes);
        AudioInterop.Check(
            NativeMethods.acacia_audio_set_memory_limit(RequireHandle(), Category(category), (ulong)bytes),
            "Audio memory limit change failed"
        );
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_memory_release(_handle), "Audio memory release failed");
    }

    private static int Category(AudioMemoryCategory? category)
    {
        if (category is not { } value)
            return -1;
        EnumGuards.ThrowIfUndefined(value, nameof(category));
        return (int)value;
    }
}
