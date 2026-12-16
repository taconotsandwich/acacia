namespace Acacia.Engine;

internal readonly record struct AudioProcessorStatus(
    AudioProcessorKind Kind,
    ulong FaultCount,
    ulong LiveInstances,
    int ParameterCount
);
