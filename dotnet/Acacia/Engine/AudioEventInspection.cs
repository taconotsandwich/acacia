using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed record AudioEventInspection(
    uint Id,
    string Name,
    string? AssetReference,
    uint? Parent,
    string Bus,
    EventState State,
    float Volume,
    float PlaybackRate,
    bool Paused,
    bool Released,
    double TimelinePosition,
    IReadOnlyList<AudioVoiceId> Voices,
    IReadOnlyList<AudioVoiceId> RetiringVoices,
    IReadOnlyList<AudioEventParameterInspection> Parameters,
    IReadOnlyList<AudioBuiltinParameterInspection> Builtins,
    string? Error
);
