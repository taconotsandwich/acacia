#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>A playback's result and its remaining contribution to the pose.</summary>
public readonly record struct PlaybackStatus(PlaybackResult Result, PlaybackContribution Contribution)
{
    /// <summary>Nothing is known about the handle.</summary>
    public static PlaybackStatus Unknown => new(PlaybackResult.Unknown, PlaybackContribution.None);
}
