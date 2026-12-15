namespace Acacia.Engine.Timeline;

/// <summary>A declared binding slot in a reusable timeline asset.</summary>
public readonly record struct TimelineBindingSlot(
    TimelineBindingId Id,
    TimelineBindingKind Kind,
    bool Required);
