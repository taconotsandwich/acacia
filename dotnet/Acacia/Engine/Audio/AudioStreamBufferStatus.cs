namespace Acacia.Engine.Audio;

/// <summary>Encoded clip buffering at the latest worker round. Capacities sum source frames across decoders.</summary>
public readonly record struct AudioStreamBufferStatus(
    int ActiveDecoders,
    int PendingDecoders,
    ulong BufferedFrames,
    ulong CapacityFrames,
    ulong RequestedCapacityFrames,
    long RefillCount,
    ulong DecodedFrames
);
