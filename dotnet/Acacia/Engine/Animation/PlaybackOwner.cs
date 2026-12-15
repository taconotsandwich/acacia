#nullable enable

namespace Acacia.Engine.Animation;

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
