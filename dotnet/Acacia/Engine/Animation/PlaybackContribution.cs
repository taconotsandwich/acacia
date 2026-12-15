#nullable enable

namespace Acacia.Engine.Animation;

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
