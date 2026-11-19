namespace Acacia.Engine;

/// <summary>The sample format of a captured file.</summary>
public enum AudioCaptureFormat : byte
{
    /// <summary>16-bit PCM, which every player reads; the mix clips at full scale.</summary>
    Int16 = 0,
    /// <summary>32-bit float, the mix as rendered.</summary>
    Float32 = 1,
}

/// <summary>How to capture a bus.</summary>
public readonly record struct AudioCaptureOptions
{
    public AudioCaptureOptions() { }

    public AudioCaptureFormat Format { get; init; } = AudioCaptureFormat.Int16;
    /// <summary>
    /// How much audio the ring holds before frames drop. The writer thread drains it every few milliseconds, so this only
    /// has to cover a stall of the disk.
    /// </summary>
    public uint BufferMs { get; init; } = 1000;
}

/// <summary>Where a capture stands.</summary>
/// <param name="Frames">Frames written to the file.</param>
/// <param name="DroppedFrames">Frames the ring had no room for.</param>
/// <param name="Paused">Whether new blocks are omitted while the file stays open.</param>
/// <param name="Finished">Whether the file is closed.</param>
/// <param name="Error">The error that ended the writing early, if one did.</param>
public readonly record struct AudioCaptureStatus(ulong Frames, ulong DroppedFrames, bool Paused, bool Finished, string? Error);
