namespace Acacia.Engine;

public sealed record AudioEffectInspection(
    AudioEffect Handle,
    AudioEffectKind Kind,
    bool Bypass,
    AudioEffectLoadState LoadState,
    string? LoadError,
    ulong LatencyFrames,
    AudioCpuCost Cost,
    IReadOnlyList<AudioEffectParameterInspection> Parameters,
    AudioBusId? Sidechain
);
