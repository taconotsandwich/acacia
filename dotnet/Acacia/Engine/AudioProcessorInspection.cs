namespace Acacia.Engine;

internal sealed record AudioProcessorInspection(
    ulong Id,
    string Name,
    AudioProcessorKind Kind,
    ulong LiveInstances,
    ulong FaultCount,
    IReadOnlyList<AudioEffectParameterInfo> Parameters
);
