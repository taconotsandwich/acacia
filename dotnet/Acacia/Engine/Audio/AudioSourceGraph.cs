namespace Acacia.Engine.Audio;

/// <summary>
/// Immutable prepared program. Every play owns independent mutable DSP. Disposing the program does not stop existing
/// voices.
/// </summary>
public sealed class AudioSourceGraph : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    public int SampleRate { get; }
    public AudioSourceGraphOptions Options { get; }
    public AudioGraphLayout Layout { get; }

    internal AudioSourceGraph(ulong handle, uint rate, AudioSourceGraphOptions options, AudioGraphLayout layout)
    {
        _handle = handle;
        SampleRate = (int)rate;
        Options = options;
        Layout = layout;
    }

    internal ulong Handle
    {
        get
        {
            ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
            return _handle;
        }
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_source_graph_release(_handle), "Source graph release failed");
    }
}
