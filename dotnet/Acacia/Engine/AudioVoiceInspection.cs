using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed record AudioVoiceInspection(
    AudioVoiceId Id,
    uint Bus,
    float Volume,
    float PlaybackRate,
    float Pan,
    byte Priority,
    AudioVoiceStatus Status,
    double PositionSeconds,
    double PlayedSeconds,
    bool Sustaining,
    ulong DroppedMarkers,
    bool Looping,
    AudioLoopRegion? LoopRegion,
    AudioListenerSelection Listeners,
    IReadOnlyList<AudioVoiceSend> Sends,
    IReadOnlyList<AudioEffectInspection> Effects,
    IReadOnlyList<AudioGraphInterfacePin>? GraphInputs,
    ulong? GraphId
);
