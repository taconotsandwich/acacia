namespace Acacia.Engine;

public readonly record struct AudioProcessorStatus(
    AudioProcessorKind Kind,
    ulong FaultCount,
    ulong LiveInstances,
    int ParameterCount
);
