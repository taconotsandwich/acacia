namespace Acacia.Engine.Audio;

/// <summary>Playback state for a runtime audio voice.</summary>
public enum AudioPlaybackState : byte
{
    Invalid = 0,
    Playing = 1,
    Paused = 2,
    Stopping = 3,
    Virtualized = 4,
    Finished = 5,
}
