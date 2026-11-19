namespace Acacia.Engine;

public readonly record struct AudioRecordingOptions
{
    public AudioRecordingOptions() { }
    public uint MaxFrames { get; init; } = 2_880_000;

    internal void Validate()
    {
        if (MaxFrames is 0 or > 67_108_864)
            throw new ArgumentOutOfRangeException(nameof(MaxFrames), "Recording must fit a positive 256 MiB PCM buffer at the source channel count.");
    }
}

public readonly record struct AudioRecordingStatus(
    ulong Frames, ulong MaxFrames, ulong DroppedFrames, ulong Discontinuities,
    bool Paused, bool Finished, bool LimitReached)
{
    internal static AudioRecordingStatus FromNative(FfiAudioRecordingStatus value) =>
        new(value.Frames, value.MaxFrames, value.DroppedFrames, value.Discontinuities,
            value.Paused != 0, value.Finished != 0, value.LimitReached != 0);
}

public readonly record struct AudioRecordedClip(AssetHandle<AudioClipAsset> Clip, AudioRecordingStatus Status);

/// <summary>A bounded take recorded without per-frame reads. Dispose discards it; Finish returns an owned clip.</summary>
public sealed unsafe class AudioRecording : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    internal AudioRecording(ulong handle)
    {
        if (handle == 0) throw new ArgumentException("Recording must not be zero.", nameof(handle));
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
            AudioInterop.Check(NativeMethods.acacia_audio_recording_get_format(RequireHandle(), (IntPtr)(&value)), "Recording format read failed");
            return new(value.SampleRate, value.Channels);
        }
    }

    public AudioRecordingStatus Status
    {
        get
        {
            FfiAudioRecordingStatus value;
            AudioInterop.Check(NativeMethods.acacia_audio_recording_get_status(RequireHandle(), (IntPtr)(&value)), "Recording status read failed");
            return AudioRecordingStatus.FromNative(value);
        }
    }

    /// <summary>Pauses omit captured blocks without inserting silence.</summary>
    public bool Paused
    {
        get => Status.Paused;
        set => AudioInterop.Check(NativeMethods.acacia_audio_recording_set_paused(RequireHandle(), value ? (byte)1 : (byte)0), "Recording pause failed");
    }

    public void Stop() => AudioInterop.Check(NativeMethods.acacia_audio_recording_stop(RequireHandle()), "Recording stop failed");

    /// <summary>Consumes this take and returns committed frames. An in-flight callback may be omitted. The caller owns and disposes the resulting Clip handle.</summary>
    public AudioRecordedClip Finish()
    {
        byte* id = stackalloc byte[16];
        ulong handle;
        FfiAudioRecordingStatus status;
        AudioInterop.Check(NativeMethods.acacia_audio_recording_finish(RequireHandle(), (IntPtr)id, (IntPtr)(&handle), (IntPtr)(&status)), "Recording finish failed");
        Interlocked.Exchange(ref _disposed, 1);
        return new(AudioClipAsset.FromNative(id, handle), AudioRecordingStatus.FromNative(status));
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_recording_release(_handle), "Recording release failed");
    }
}

public static partial class AudioMixer
{
    /// <summary>Record post-fader bus PCM into a bounded take.</summary>
    public static unsafe AudioRecording StartRecording(AudioBusId bus, AudioRecordingOptions? options = null)
    {
        AudioRecordingOptions resolved = options ?? new AudioRecordingOptions();
        resolved.Validate();
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_start_recording(bus.Value, resolved.MaxFrames, (IntPtr)(&handle)), "Bus recording failed");
        return new AudioRecording(handle);
    }
}
