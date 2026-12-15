#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

/// <summary>What a montage request does when its slot is already held.</summary>
public enum SlotReplacement : byte
{
    /// <summary>The request is refused and its result reads <see cref="PlaybackResult.Rejected"/>.</summary>
    Reject = 0,

    /// <summary>The holder is interrupted and fades out under the new montage.</summary>
    BlendOut = 1,

    /// <summary>The holder is interrupted and its pose goes at once.</summary>
    Cut = 2,
}
