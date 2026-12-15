namespace Acacia.Engine;

public readonly record struct AudioCommandReplayProgress(
    ulong PositionFrames,
    ulong TotalFrames,
    uint SampleRate,
    ushort Channels,
    bool Finished
);
