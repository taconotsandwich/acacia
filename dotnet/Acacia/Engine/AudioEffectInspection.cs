using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed record AudioEffectInspection(
    AudioEffect Handle,
    AudioEffectKind Kind,
    bool Bypass,
    AudioEffectLoadState LoadState,
    ulong LatencyFrames,
    AudioCpuCost Cost,
    IReadOnlyList<AudioEffectParameterInspection> Parameters,
    AudioBusId? Sidechain
);
