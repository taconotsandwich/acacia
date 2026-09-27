namespace Acacia.Engine;

public enum AudioTimestampSource : byte
{
    Estimated,
    Host,
    AudioContext,
    Dsp,
}

/// <summary>Metadata for the first returned frame. Gaps are reported once, on the first read after the gap.</summary>
public readonly record struct AudioPcmRead(
    int Frames, ulong SourceFrame, ulong HostTimeNanos, ulong DspSample, uint DspSampleRate,
    ulong DroppedFrames, bool Discontinuous, AudioTimestampSource TimestampSource)
{
    internal static AudioPcmRead FromNative(FfiAudioPcmRead read) =>
        new(checked((int)read.Frames), read.SourceFrame, read.HostTimeNanos, read.DspSample,
            read.DspSampleRate, read.DroppedFrames, read.Discontinuous != 0, (AudioTimestampSource)read.TimestampSource);
}

public readonly record struct AudioPcmOptions
{
    public AudioPcmOptions() { }
    public uint CapacityFrames { get; init; } = 4096;

    internal void Validate()
    {
        if (CapacityFrames is 0 or > 1_048_576)
            throw new ArgumentOutOfRangeException(nameof(CapacityFrames), "PCM capacity must be in 1..=1048576 frames.");
    }
}

public readonly record struct AudioPcmFormat(uint SampleRate, ushort Channels);
public readonly record struct AudioPcmStatus(ulong AvailableFrames, ulong DroppedFrames, bool Finished);

/// <summary>An independent bounded PCM reader. Dispose stops only this subscription.</summary>
public sealed unsafe class AudioPcmSubscription : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    internal AudioPcmSubscription(ulong handle)
    {
        if (handle == 0) throw new ArgumentException("PCM subscription must not be zero.", nameof(handle));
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
            AudioInterop.Check(NativeMethods.acacia_audio_pcm_get_format(RequireHandle(), (IntPtr)(&value)), "PCM format read failed");
            return new(value.SampleRate, value.Channels);
        }
    }

    public AudioPcmStatus Status
    {
        get
        {
            FfiAudioPcmStatus value;
            AudioInterop.Check(NativeMethods.acacia_audio_pcm_get_status(RequireHandle(), (IntPtr)(&value)), "PCM status read failed");
            return new(value.AvailableFrames, value.DroppedFrames, value.Finished != 0);
        }
    }

    /// <summary>Read at most one timestamped block into whole interleaved frames; queued frames remain readable after Stop.</summary>
    public AudioPcmRead Read(Span<float> destination)
    {
        fixed (float* data = destination)
        {
            FfiAudioPcmRead read;
            AudioInterop.Check(NativeMethods.acacia_audio_pcm_read(RequireHandle(), (IntPtr)data, destination.Length, (IntPtr)(&read)), "PCM read failed");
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

public static partial class AudioMixer
{
    /// <summary>Subscribe to post-fader bus PCM. The master tap precedes the global master-volume control.</summary>
    public static unsafe AudioPcmSubscription SubscribePcm(AudioBusId bus, AudioPcmOptions? options = null)
    {
        AudioPcmOptions resolved = options ?? new AudioPcmOptions();
        resolved.Validate();
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_subscribe_pcm(bus.Value, resolved.CapacityFrames, (IntPtr)(&handle)), "PCM subscription failed");
        return new AudioPcmSubscription(handle);
    }
}
