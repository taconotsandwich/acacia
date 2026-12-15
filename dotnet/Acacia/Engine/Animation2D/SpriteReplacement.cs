#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <summary>What a tracked sprite play does when the animator is already playing.</summary>
public enum SpriteReplacement : byte
{
    /// <summary>What runs reads <see cref="PlaybackResult.Interrupted"/> and the new clip takes over.</summary>
    Interrupt = 0,

    /// <summary>What runs carries on and the request reads <see cref="PlaybackResult.Rejected"/>.</summary>
    Reject = 1,
}
