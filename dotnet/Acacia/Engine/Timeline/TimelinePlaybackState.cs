namespace Acacia.Engine.Timeline;

/// <summary>
/// What a <see cref="TimelinePlayer"/> is doing. How its playback ended is
/// <see cref="TimelinePlayer.Result"/>.
/// </summary>
public enum TimelinePlaybackState : byte
{
    /// <summary>Not playing; nothing is sampled.</summary>
    Stopped = 0,

    /// <summary>Advancing, with a sample each frame.</summary>
    Playing = 1,

    /// <summary>Held at the current time.</summary>
    Paused = 2,
}
