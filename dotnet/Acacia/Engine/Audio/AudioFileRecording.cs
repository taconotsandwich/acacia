namespace Acacia.Engine.Audio;

/// <summary>
/// Bounded input capture into a new WAV and timing journal. Stop and Dispose finalize asynchronously; Finish waits.
/// </summary>
public sealed unsafe class AudioFileRecording : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    internal AudioFileRecording(ulong handle)
    {
        if (handle == 0)
            throw new ArgumentException("File recording must not be zero.", nameof(handle));
        _handle = handle;
    }

    public static string TimingPath(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        return path + ".timing.jsonl";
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
                NativeMethods.acacia_audio_file_recording_get_format(RequireHandle(), (IntPtr)(&value)),
                "File recording format read failed"
            );
            return new((int)value.SampleRate, value.Channels);
        }
    }

    public AudioFileRecordingStatus Status
    {
        get
        {
            ulong handle = RequireHandle();
            FfiAudioFileRecordingStatus value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_file_recording_get_status(handle, (IntPtr)(&value)),
                "File recording status read failed"
            );
            string? error =
                value.HasError == 0
                    ? null
                    : AudioInterop.ReadText(0, (_, buffer, capacity) =>
                        NativeMethods.acacia_audio_file_recording_get_error(handle, buffer, capacity)
                    );
            return AudioFileRecordingStatus.FromNative(value, error);
        }
    }

    public void Stop() =>
        AudioInterop.Check(
            NativeMethods.acacia_audio_file_recording_stop(RequireHandle()),
            "File recording stop failed"
        );

    /// <summary>Waits for disk IO and consumes this handle. Inspect Error before using the files.</summary>
    public AudioFileRecordingStatus Finish()
    {
        FfiAudioFileRecordingStatus status;
        AudioInterop.Check(
            NativeMethods.acacia_audio_file_recording_finish(RequireHandle(), (IntPtr)(&status)),
            "File recording finish failed"
        );
        Interlocked.Exchange(ref _disposed, 1);
        string? error = status.HasError == 0 ? null : NativeErrors.TakeLastError() ?? string.Empty;
        return AudioFileRecordingStatus.FromNative(status, error);
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(
                NativeMethods.acacia_audio_file_recording_release(_handle),
                "File recording release failed"
            );
    }
}
