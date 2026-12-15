namespace Acacia.Engine.Timeline;

/// <summary>Marker event emitted by <see cref="TimelinePlayer"/>.</summary>
public readonly record struct TimelineMarkerEvent(
    TimelineMarkerId Id,
    MarkerTypeId TypeId,
    TimelineBindingId? BindingId,
    IReadOnlyDictionary<string, string> Payload
);
