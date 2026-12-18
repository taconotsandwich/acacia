namespace Acacia.Engine.Audio;

/// <summary>How to capture a bus.</summary>
public readonly record struct AudioCaptureOptions
{
    public AudioCaptureOptions() { }

    public AudioCaptureFormat Format { get; init; } = AudioCaptureFormat.Int16;

    /// <summary>
    /// How much audio the ring holds before frames drop. The writer thread drains it every few milliseconds, so this
    /// only
    /// has to cover a stall of the disk.
    /// </summary>
    public uint BufferMs { get; init; } = 1000;
}
