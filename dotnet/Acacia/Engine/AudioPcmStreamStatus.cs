namespace Acacia.Engine;

public readonly record struct AudioPcmStreamStatus(
    ulong CapacityFrames,
    ulong BufferedFrames,
    ulong WritableFrames,
    ulong UnderrunFrames,
    ulong Generation,
    AudioStreamCursor? Cursor,
    bool Finished,
    bool VoiceFinished
);
