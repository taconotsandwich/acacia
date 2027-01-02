namespace Acacia.Engine.Audio;

/// <summary>
/// A bounded take recorded without per-frame reads. Dispose discards it; Finish returns an owned clip.
/// </summary>
public sealed unsafe class AudioRecording : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    internal AudioRecording(ulong handle)
    {
        if (handle == 0)
            throw new ArgumentException("Recording must not be zero.", nameof(handle));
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
                NativeMethods.acacia_audio_recording_get_format(RequireHandle(), (IntPtr)(&value)),
                "Recording format read failed"
            );
            return new((int)value.SampleRate, value.Channels);
        }
    }

    public AudioRecordingStatus Status
    {
        get
        {
            FfiAudioRecordingStatus value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_recording_get_status(RequireHandle(), (IntPtr)(&value)),
                "Recording status read failed"
            );
            return AudioRecordingStatus.FromNative(value);
        }
    }

    /// <summary>Pauses omit captured blocks without inserting silence.</summary>
    public bool Paused
    {
        get => Status.Paused;
        set =>
            AudioInterop.Check(
                NativeMethods.acacia_audio_recording_set_paused(RequireHandle(), value ? (byte)1 : (byte)0),
                "Recording pause failed"
            );
    }

    public void Stop() =>
        AudioInterop.Check(NativeMethods.acacia_audio_recording_stop(RequireHandle()), "Recording stop failed");

    /// <summary>
    /// Consumes this take and returns committed frames. An in-flight callback may be omitted. The caller owns and
    /// disposes the resulting Clip handle.
    /// </summary>
    public AudioRecordedClip Finish()
    {
        byte* id = stackalloc byte[16];
        ulong handle;
        FfiAudioRecordingStatus status;
        AudioInterop.Check(
            NativeMethods.acacia_audio_recording_finish(
                RequireHandle(),
                (IntPtr)id,
                (IntPtr)(&handle),
                (IntPtr)(&status)
            ),
            "Recording finish failed"
        );
        Interlocked.Exchange(ref _disposed, 1);
        return new(RuntimeAudioClip.FromNative(id, handle), AudioRecordingStatus.FromNative(status));
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_recording_release(_handle), "Recording release failed");
    }
}
