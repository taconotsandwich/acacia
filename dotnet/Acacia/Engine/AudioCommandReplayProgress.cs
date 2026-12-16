namespace Acacia.Engine;

internal readonly record struct AudioCommandReplayProgress(
    ulong PositionFrames,
    ulong TotalFrames,
    uint SampleRate,
    ushort Channels,
    bool Finished
);
