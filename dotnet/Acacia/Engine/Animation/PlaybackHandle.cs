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

    internal PlaybackHandle(ulong id)
    {
        _id = id;
    }

    /// <summary>Whether this handle was issued by an animator (non-zero id).</summary>
    public bool IsValid => _id != 0;

    public bool Equals(PlaybackHandle other) => _id == other._id;

    public override bool Equals(object? obj) => obj is PlaybackHandle h && Equals(h);

    public override int GetHashCode() => _id.GetHashCode();

    public static bool operator ==(PlaybackHandle a, PlaybackHandle b) => a._id == b._id;

    public static bool operator !=(PlaybackHandle a, PlaybackHandle b) => a._id != b._id;
}
