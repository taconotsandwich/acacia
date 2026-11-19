namespace Acacia.Engine;

public sealed record AudioCommandCaptureOptions
{
    public uint MaxCheckpointBytes { get; init; } = 16 * 1024 * 1024;
    public uint MaxInputBytes { get; init; } = 16 * 1024 * 1024;
    public uint MaxCommands { get; init; } = 4096;
    public uint MaxPayloadBytes { get; init; } = 16 * 1024 * 1024;
    public uint MaxRenderBlocks { get; init; } = 65536;

    internal FfiAudioCommandCaptureOptions ToNative() => new()
    {
        MaxCheckpointBytes = MaxCheckpointBytes, MaxInputBytes = MaxInputBytes,
        MaxCommands = MaxCommands, MaxPayloadBytes = MaxPayloadBytes, MaxRenderBlocks = MaxRenderBlocks,
    };
}

public sealed unsafe class AudioCommandCapture : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    private AudioCommandCapture(ulong handle) => _handle = handle;

    internal static AudioCommandCapture Start(AudioCommandCaptureOptions? options)
    {
        var value = (options ?? new AudioCommandCaptureOptions()).ToNative();
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_command_capture_start((IntPtr)(&value), (IntPtr)(&handle)),
            "Command capture start failed");
        return new(handle);
    }

    private ulong RequireHandle()
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        return _handle;
    }

    public void Stop() => AudioInterop.Check(NativeMethods.acacia_audio_command_capture_stop(RequireHandle()),
        "Command capture stop failed");

    public AudioCommandCaptureLog Snapshot()
    {
        ulong log;
        AudioInterop.Check(NativeMethods.acacia_audio_command_capture_snapshot(RequireHandle(), (IntPtr)(&log)),
            "Command capture snapshot failed");
        try
        {
            ulong length;
            AudioInterop.Check(NativeMethods.acacia_audio_command_log_size(log, (IntPtr)(&length)), "Command log size failed");
            byte[] bytes = new byte[checked((int)length)];
            fixed (byte* data = bytes)
            {
                uint read;
                AudioInterop.Check(NativeMethods.acacia_audio_command_log_read(log, 0, (IntPtr)data,
                    (uint)bytes.Length, (IntPtr)(&read)), "Command log read failed");
                if (read != bytes.Length) throw new InvalidOperationException("Incomplete command log read.");
            }
            return AudioCommandCaptureLog.FromOwnedJson(bytes);
        }
        finally
        {
            AudioInterop.Check(NativeMethods.acacia_audio_command_log_release(log), "Command log release failed");
        }
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_command_capture_release(_handle), "Command capture release failed");
    }
}
