namespace Acacia.Engine.Audio;

/// <summary>Where a capture stands.</summary>
/// <param name="Frames">Frames written to the file.</param>
/// <param name="DroppedFrames">Frames the ring had no room for.</param>
/// <param name="Paused">Whether new blocks are omitted while the file stays open.</param>
/// <param name="Finished">Whether the file is closed.</param>
/// <param name="Error">The error that ended the writing early, if one did.</param>
public readonly record struct AudioCaptureStatus(
    ulong Frames,
    ulong DroppedFrames,
    bool Paused,
    bool Finished,
    string? Error
);
