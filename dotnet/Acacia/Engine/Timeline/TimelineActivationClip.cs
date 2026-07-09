namespace Acacia.Engine.Timeline;

/// <summary>
/// Activation-track clip. Toggles the target node's enabled state at the clip boundary;
/// carries no curve data.
/// </summary>
/// <remarks>
/// Spec: the design notes section 4.2.
/// </remarks>
public sealed class TimelineActivationClip : TimelineClip
{
    /// <summary>
    /// True (default): the node is enabled while the playback head is inside this clip and
    /// disabled outside. False: the inverse -- the clip represents a "disabled window".
    /// </summary>
    public bool ActiveWhenInClip { get; set; } = true;

    /// <summary>Construct an activation clip with timing only.</summary>
    public TimelineActivationClip(TimelineClipId id, float startTime, float duration)
        : base(id, startTime, duration) { }
}
