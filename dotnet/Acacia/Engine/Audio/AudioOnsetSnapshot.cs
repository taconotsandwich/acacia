namespace Acacia.Engine.Audio;

/// <summary>Newest hop and cumulative event counts since start/reset. Overflow drops new events.</summary>
public readonly record struct AudioOnsetSnapshot(
    float Flux,
    float Threshold,
    float Rms,
    uint SampleRate,
    ulong DspSample,
    ulong Sequence,
    ulong OnsetCount,
    ulong LastOnsetSample,
    ulong DroppedEvents
);
