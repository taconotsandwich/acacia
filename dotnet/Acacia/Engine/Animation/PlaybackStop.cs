#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>How a stop removes a playback from the pose.</summary>
public enum PlaybackStop : byte
{
    /// <summary>Fade out through the playback's own blend.</summary>
    BlendOut = 0,

    /// <summary>Remove its pose at once.</summary>
    Immediate = 1,
}
