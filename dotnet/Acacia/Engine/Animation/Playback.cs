#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>
/// Identifies one playback on one animator. A handle stays readable after its
/// playback ends: the result is kept until the handle or its owner is released,
/// or until 32 newer results have replaced it, and reads
/// <see cref="PlaybackResult.Unknown"/> after that.
/// </summary>
public readonly struct PlaybackHandle : IEquatable<PlaybackHandle>
{
    internal readonly ulong _id;

    internal PlaybackHandle(ulong id) { _id = id; }

    /// <summary>Whether this handle was issued by an animator (non-zero id).</summary>
    public bool IsValid => _id != 0;

    public bool Equals(PlaybackHandle other) => _id == other._id;
    public override bool Equals(object? obj) => obj is PlaybackHandle h && Equals(h);
    public override int GetHashCode() => _id.GetHashCode();
    public static bool operator ==(PlaybackHandle a, PlaybackHandle b) => a._id == b._id;
    public static bool operator !=(PlaybackHandle a, PlaybackHandle b) => a._id != b._id;
}

/// <summary>
/// Whoever started a playback or wrote a temporary parameter, as an identity the
/// caller chooses. Releasing the owner stops what it started and withdraws what
/// it wrote.
/// </summary>
public readonly record struct PlaybackOwner(ulong Value)
{
    /// <summary>No owner: nothing but an explicit stop ends the playback early.</summary>
    public static PlaybackOwner None => default;
}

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

/// <summary>What a playback still adds to the pose, whatever its result is.</summary>
public enum PlaybackContribution : byte
{
    /// <summary>Nothing.</summary>
    None = 0,
    /// <summary>The pose comes from it and it holds its slot or channel.</summary>
    Active = 1,
    /// <summary>It is fading out without any authority over what follows.</summary>
    Outgoing = 2,
}

/// <summary>How a stop removes a playback from the pose.</summary>
public enum PlaybackStop : byte
{
    /// <summary>Fade out through the playback's own blend.</summary>
    BlendOut = 0,
    /// <summary>Remove its pose at once.</summary>
    Immediate = 1,
}

/// <summary>A playback's result and its remaining contribution to the pose.</summary>
public readonly record struct PlaybackStatus(PlaybackResult Result, PlaybackContribution Contribution)
{
    /// <summary>Nothing is known about the handle.</summary>
    public static PlaybackStatus Unknown => new(PlaybackResult.Unknown, PlaybackContribution.None);
}
