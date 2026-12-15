#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>Which endings satisfy a wait.</summary>
public enum PlaybackWaitCondition
{
    /// <summary>Only completing. Any other ending fails the wait.</summary>
    Completed,

    /// <summary>Any ending.</summary>
    Ended,
}
