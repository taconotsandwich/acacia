namespace Acacia.Engine;

[Flags]
internal enum FfiAudioPlayOptionFlags : uint
{
    None = 0,
    Bus = 1u << 0,
    Volume = 1u << 1,
    PlaybackRate = 1u << 2,
    Pan = 1u << 3,
    StartTime = 1u << 4,
    Looping = 1u << 5,
    Priority = 1u << 6,
    FadeIn = 1u << 7,
    Attenuation = 1u << 8,
    Cone = 1u << 9,
    Occlusion = 1u << 10,
    StartSample = 1u << 11,
    MusicalStart = 1u << 16,
    Spatializer = 1u << 12,
    IgnoreClipMarkers = 1u << 13,
    LoopRegion = 1u << 14,
    TimeStretch = 1u << 15,
    Listeners = 1u << 17,
    Placement = 1u << 18,
}
