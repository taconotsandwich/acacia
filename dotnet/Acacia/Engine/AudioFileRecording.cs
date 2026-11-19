namespace Acacia.Engine;

public readonly record struct AudioFileRecordingOptions
{
    public AudioFileRecordingOptions() { }
    public AudioCaptureFormat Format { get; init; } = AudioCaptureFormat.Float32;
    public uint BufferMs { get; init; } = 1000;
    public ulong MaxFrames { get; init; } = 2_880_000;

    internal void Validate()
    {
        EnumGuards.ThrowIfUndefined(Format, nameof(Format));
        if (BufferMs is 0 or > 10_000)
            throw new ArgumentOutOfRangeException(nameof(BufferMs), "Queue duration must be in 1..=10000 ms.");
        if (MaxFrames == 0 || MaxFrames > (uint.MaxValue - 60ul) / (Format == AudioCaptureFormat.Int16 ? 2ul : 4ul))
            throw new ArgumentOutOfRangeException(nameof(MaxFrames), "Frames must fit a positive RIFF WAVE file at the source channel count.");
    }
}

/// <summary>DroppedFrames counts gaps before saved spans. QueueDroppedFrames includes trailing queue loss and overlaps it; do not add them. At LimitReached it can include audio beyond the saved prefix; use the timeline's span gaps to assess that prefix.</summary>
public readonly record struct AudioFileRecordingStatus(
    ulong Frames, ulong MaxFrames, ulong DroppedFrames, ulong QueueDroppedFrames,
    ulong Discontinuities, bool Finished, bool LimitReached, string? Error)
{
    internal static AudioFileRecordingStatus FromNative(FfiAudioFileRecordingStatus value, string? error) =>
        new(value.Frames, value.MaxFrames, value.DroppedFrames, value.QueueDroppedFrames,
            value.Discontinuities, value.Finished != 0, value.LimitReached != 0, error);
}

/// <summary>Bounded input capture into a new WAV and timing journal. Stop and Dispose finalize asynchronously; Finish waits.</summary>
public sealed unsafe class AudioFileRecording : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    internal AudioFileRecording(ulong handle)
    {
        if (handle == 0) throw new ArgumentException("File recording must not be zero.", nameof(handle));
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
            AudioInterop.Check(NativeMethods.acacia_audio_file_recording_get_format(RequireHandle(), (IntPtr)(&value)), "File recording format read failed");
            return new(value.SampleRate, value.Channels);
        }
    }

    public AudioFileRecordingStatus Status
    {
        get
        {
            ulong handle = RequireHandle();
            FfiAudioFileRecordingStatus value;
            AudioInterop.Check(NativeMethods.acacia_audio_file_recording_get_status(handle, (IntPtr)(&value)), "File recording status read failed");
            string? error = value.HasError == 0 ? null : AudioInterop.ReadText(0,
                (_, buffer, capacity) => NativeMethods.acacia_audio_file_recording_get_error(handle, buffer, capacity));
            return AudioFileRecordingStatus.FromNative(value, error);
        }
    }

    public void Stop() => AudioInterop.Check(NativeMethods.acacia_audio_file_recording_stop(RequireHandle()), "File recording stop failed");

    /// <summary>Waits for disk IO and consumes this handle. Inspect Error before using the files.</summary>
    public AudioFileRecordingStatus Finish()
    {
        FfiAudioFileRecordingStatus status;
        AudioInterop.Check(NativeMethods.acacia_audio_file_recording_finish(RequireHandle(), (IntPtr)(&status)), "File recording finish failed");
        Interlocked.Exchange(ref _disposed, 1);
        string? error = status.HasError == 0 ? null : NativeErrors.TakeLastError() ?? string.Empty;
        return AudioFileRecordingStatus.FromNative(status, error);
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_file_recording_release(_handle), "File recording release failed");
    }
}
