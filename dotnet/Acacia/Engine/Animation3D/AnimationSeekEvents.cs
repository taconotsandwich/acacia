#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>Which tag events a seek lets through.</summary>
public enum AnimationSeekEvents : byte
{
    /// <summary>None on this animator for the update the seek lands in.</summary>
    Silent = 0,

    /// <summary>Ranges fire for where the seek lands. Points it jumps over do not.</summary>
    ResolveRanges = 1,
}
