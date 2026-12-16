#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>How a playback ended, which is the result a waiter sees.</summary>
public enum PlaybackResult : byte
{
    /// <summary>Nothing is known about this handle: never issued, released or evicted.</summary>
    Unknown = 0,

    /// <summary>Still running, or requested and waiting for its animator to apply it.</summary>
    Active = 1,

    /// <summary>Played to its end.</summary>
    Completed = 2,

    /// <summary>Another playback took its place.</summary>
    Interrupted = 3,

    /// <summary>Its owner or a caller stopped it.</summary>
    Cancelled = 4,

    /// <summary>The animator, its entity or the asset the playback needed is gone.</summary>
    TargetLost = 5,

    /// <summary>The request never started.</summary>
    Rejected = 6,
}
