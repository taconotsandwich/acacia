namespace Acacia.Engine.Audio;

/// <summary>An independent bounded PCM reader. Dispose stops only this subscription.</summary>
public sealed unsafe class AudioPcmSubscription : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    internal AudioPcmSubscription(ulong handle)
    {
        if (handle == 0)
            throw new ArgumentException("PCM subscription must not be zero.", nameof(handle));
        _handle = handle;
    }

    private ulong RequireHandle()
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        return _handle;
    }

    public AudioPcmFormat Format
    {
        get
        {
            FfiAudioPcmFormat value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_pcm_get_format(RequireHandle(), (IntPtr)(&value)),
                "PCM format read failed"
            );
            return new((int)value.SampleRate, value.Channels);
        }
    }

    public AudioPcmStatus Status
    {
        get
        {
            FfiAudioPcmStatus value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_pcm_get_status(RequireHandle(), (IntPtr)(&value)),
                "PCM status read failed"
            );
            return new(value.AvailableFrames, value.DroppedFrames, value.Finished != 0);
        }
    }

    /// <summary>
    /// Read at most one timestamped block into whole interleaved frames; queued frames remain readable after Stop.
    /// </summary>
    public AudioPcmRead Read(Span<float> destination)
    {
        fixed (float* data = destination)
        {
            FfiAudioPcmRead read;
            AudioInterop.Check(
                NativeMethods.acacia_audio_pcm_read(RequireHandle(), (IntPtr)data, destination.Length, (IntPtr)(&read)),
                "PCM read failed"
            );
            return AudioPcmRead.FromNative(read);
        }
    }

    public void Stop() => AudioInterop.Check(NativeMethods.acacia_audio_pcm_stop(RequireHandle()), "PCM stop failed");

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_pcm_release(_handle), "PCM release failed");
    }
}
