using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed record AudioBusInspection(
    uint Id,
    string Path,
    uint? Parent,
    AudioVcaId? Vca,
    float Volume,
    bool Muted,
    bool Soloed,
    bool Paused,
    AudioMeterInspection Meter,
    AudioBusCpuCost Cost,
    IReadOnlyList<AudioVoiceSend> Sends,
    IReadOnlyList<AudioEffectInspection> Effects
);
