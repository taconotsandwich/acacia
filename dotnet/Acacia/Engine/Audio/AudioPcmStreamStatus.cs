using Acacia.Engine.Window;

namespace Acacia.Engine.Audio;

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
