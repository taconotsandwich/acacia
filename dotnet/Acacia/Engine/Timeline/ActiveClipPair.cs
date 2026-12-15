namespace Acacia.Engine.Timeline;

/// <summary>
/// Resolved set of clips active on a track at a given timeline time, ordered earliest
/// first. Overlap is capped at two clips; <see cref="Secondary"/> is null when only
/// one clip is active.
/// </summary>
public readonly record struct ActiveClipPair(
    TimelineClip? Primary,
    TimelineClip? Secondary);
