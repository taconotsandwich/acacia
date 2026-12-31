namespace Acacia.Engine.Audio;

/// <summary>
/// Keeps the first block of a streamed clip decoded until disposed. A clip that was reloaded or rewritten needs a new
/// one.
/// </summary>
public sealed class AudioStreamPrefetch : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    internal AudioStreamPrefetch(ulong handle) => _handle = handle;

    /// <summary>How many frames of the clip stay decoded.</summary>
    public unsafe ulong Frames
    {
        get
        {
            ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
            ulong frames;
            AudioInterop.Check(
                NativeMethods.acacia_audio_stream_prefetch_get_frames(_handle, (IntPtr)(&frames)),
                "Stream prefetch read failed"
            );
            return frames;
        }
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(
                NativeMethods.acacia_audio_stream_prefetch_release(_handle),
                "Stream prefetch release failed"
            );
    }
}
