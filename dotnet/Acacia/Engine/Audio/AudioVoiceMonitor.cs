namespace Acacia.Engine.Audio;

/// <summary>
/// Reads one voice's render state, timeline and crossed markers. Get one with
/// <see cref="AudioVoice.GetMonitor" /> and dispose it when done.
/// </summary>
public sealed class AudioVoiceMonitor : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    internal AudioVoiceMonitor(ulong handle)
    {
        if (handle == 0)
            throw new ArgumentException("Audio monitor handle must not be zero.", nameof(handle));
        _handle = handle;
    }

    /// <summary>Read the voice's render state and timeline.</summary>
    public unsafe AudioVoiceStatus Read()
    {
        ThrowIfDisposed();
        FfiAudioVoiceStatus value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_monitor_read(_handle, (IntPtr)(&value)),
            "Audio voice monitor read failed"
        );
        return AudioVoiceStatus.FromNative(value);
    }

    /// <summary>Take the oldest marker the voice crossed, or return false when none is queued.</summary>
    public unsafe bool TryReadMarker(out AudioVoiceMarker marker)
    {
        ThrowIfDisposed();
        FfiAudioVoiceMarker value;
        int result = NativeMethods.acacia_audio_voice_monitor_poll_marker(_handle, (IntPtr)(&value));
        if (result is not (0 or 1))
            throw new InvalidOperationException(NativeErrors.Describe("Audio voice marker read failed"));
        marker = result == 1 ? new AudioVoiceMarker(value.Index, value.DspSample) : default;
        return result == 1;
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_monitor_release(_handle),
                "Audio voice monitor release failed"
            );
    }

    private void ThrowIfDisposed() => ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
}
