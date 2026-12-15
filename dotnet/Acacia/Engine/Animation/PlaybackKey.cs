#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>
/// A key for one playback on the blackboard, so one task can start it and another can wait for it,
/// queue after it or stop it. The default is no key. It is where tasks find what they started, not
/// where it shows: a pose state shows on a graph's playback channel node, whatever key holds it.
/// </summary>
public readonly record struct PlaybackKey(uint Value)
{
    /// <summary>Gets whether this is no key.</summary>
    public bool IsNone => Value == 0;
}
