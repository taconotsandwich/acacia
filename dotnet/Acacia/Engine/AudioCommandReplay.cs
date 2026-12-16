namespace Acacia.Engine;

internal sealed unsafe partial class AudioCommandReplay : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    private AudioCommandReplay(ulong handle) => _handle = handle;

    public static AudioCommandReplay Create(AudioCommandCaptureLog log, AudioMemory memory)
    {
        ArgumentNullException.ThrowIfNull(log);
        ArgumentNullException.ThrowIfNull(memory);
        ulong memoryHandle = memory.RequireHandle();
        ulong nativeLog;
        fixed (byte* bytes = log.Json)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_log_import(
                    memoryHandle,
                    (IntPtr)bytes,
                    (ulong)log.Json.Length,
                    (IntPtr)(&nativeLog)
                ),
                "Command log import failed"
            );
        }
        try
        {
            ulong handle;
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_create(memoryHandle, nativeLog, (IntPtr)(&handle)),
                "Command replay creation failed"
            );
            return new(handle);
        }
        finally
        {
            AudioInterop.Check(NativeMethods.acacia_audio_command_log_release(nativeLog), "Command log release failed");
        }
    }

    private ulong RequireHandle()
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        return _handle;
    }

    public AudioCommandReplayProgress Progress
    {
        get
        {
            FfiAudioCommandReplayProgress value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_get_progress(RequireHandle(), (IntPtr)(&value)),
                "Command replay progress read failed"
            );
            return new(value.PositionFrames, value.TotalFrames, value.SampleRate, value.Channels, value.Finished != 0);
        }
    }

    public uint SampleRate => Progress.SampleRate;
    public ushort Channels => Progress.Channels;
    public ulong PositionFrames => Progress.PositionFrames;
    public ulong TotalFrames => Progress.TotalFrames;
    public bool IsFinished => Progress.Finished;

    public int Render(Span<float> interleaved)
    {
        ulong handle = RequireHandle();
        uint frames;
        fixed (float* samples = interleaved)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_render(
                    handle,
                    (IntPtr)samples,
                    (uint)interleaved.Length,
                    (IntPtr)(&frames)
                ),
                "Command replay rendering failed"
            );
        }
        return checked((int)frames);
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(
                NativeMethods.acacia_audio_command_replay_release(_handle),
                "Command replay release failed"
            );
    }
}
