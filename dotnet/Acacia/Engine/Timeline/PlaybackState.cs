namespace Acacia.Engine.Timeline;

/// <summary>
/// Coarse playback lifecycle state of a <c>TimelinePlayer</c>.
/// </summary>
public enum PlaybackState : byte
{
    /// <summary>Not playing. Time is at the initial offset; no sampling occurs.</summary>
    Stopped = 0,

    /// <summary>Actively advancing. <c>Update</c> samples each frame.</summary>
    Playing = 1,

    /// <summary>Frozen at the current time. <c>Update</c> does not advance.</summary>
    Paused = 2,
}
