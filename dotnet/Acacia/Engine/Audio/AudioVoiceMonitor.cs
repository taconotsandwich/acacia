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

    /// <summary>Seconds into the source where the voice plays now; loops and seeks move it back.</summary>
    public double PositionSeconds => PositionOf(ReadNative());

    /// <summary>Seconds of the source the voice has played in all; loops and seeks never take it back.</summary>
    public double PlayedSeconds => PlayedOf(ReadNative());

    /// <summary>The voice is looping inside its loop region.</summary>
    public bool Sustaining => SustainingOf(ReadNative());

    /// <summary>Markers the voice crossed while its marker queue was full, which no read returns.</summary>
    public ulong DroppedMarkers => ReadNative().DroppedMarkers;

    /// <summary>Read the voice's render state and the DSP sample of that state.</summary>
    public AudioVoiceStatus Read() => AudioVoiceStatus.FromNative(ReadNative());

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

    internal static double PositionOf(in FfiAudioVoiceStatus value)
    {
        AudioGuards.RequireNonNegative(value.PositionSeconds, nameof(value.PositionSeconds));
        return value.PositionSeconds;
    }

    internal static double PlayedOf(in FfiAudioVoiceStatus value)
    {
        AudioGuards.RequireNonNegative(value.PlayedSeconds, nameof(value.PlayedSeconds));
        return value.PlayedSeconds;
    }

    internal static bool SustainingOf(in FfiAudioVoiceStatus value) =>
        AudioInterop.ReadBool(value.Sustaining, "Audio monitor sustaining state is invalid");

    private unsafe FfiAudioVoiceStatus ReadNative()
    {
        ThrowIfDisposed();
        FfiAudioVoiceStatus value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_monitor_read(_handle, (IntPtr)(&value)),
            "Audio voice monitor read failed"
        );
        return value;
    }

    private void ThrowIfDisposed() => ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
}
