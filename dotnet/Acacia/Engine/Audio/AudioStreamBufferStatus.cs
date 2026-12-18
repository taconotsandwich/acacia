namespace Acacia.Engine.Audio;

/// <summary>Encoded clip buffering at the latest worker round. Capacities sum source frames across decoders.</summary>
public readonly record struct AudioStreamBufferStatus(
    uint ActiveDecoders,
    uint PendingDecoders,
    ulong BufferedFrames,
    ulong CapacityFrames,
    ulong RequestedCapacityFrames,
    ulong RefillCount,
    ulong DecodedFrames
);
