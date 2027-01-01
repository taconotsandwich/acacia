namespace Acacia.Engine.Audio;

/// <summary>How to capture a bus.</summary>
public readonly record struct AudioCaptureOptions
{
    private readonly uint? _bufferMs;

    public AudioCaptureFormat Format { get; init; }

    /// <summary>
    /// How much audio the ring holds before frames drop. The writer thread drains it every few milliseconds, so this
    /// only
    /// has to cover a stall of the disk.
    /// </summary>
    public uint BufferMs
    {
        get => _bufferMs ?? 1000;
        init => _bufferMs = AudioUnset.Store<uint>(value, 1000);
    }
}
